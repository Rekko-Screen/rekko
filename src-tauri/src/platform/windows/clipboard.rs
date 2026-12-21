//! Puts a screenshot on the Windows clipboard in several forms at once, so
//! each app pastes what it takes: the picture (an image editor, a chat, a
//! document), the file (File Explorer, an upload box) or its path as text (a
//! plain text box, a terminal).

use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// Copies the screenshot saved at `path`: `bgra` is its picture (top row
/// first), `png` the saved file's bytes.
pub fn copy_screenshot(path: &str, bgra: &[u8], width: u32, height: u32, png: &[u8]) -> Result<(), String> {
    let items = [
        (Some(CF_DIB), dib(bgra, width, height)),
        (None, png.to_vec()),
        (Some(CF_HDROP), hdrop(path)),
        (Some(CF_UNICODETEXT), text(path)),
    ];
    unsafe {
        open()?;
        let r = (|| {
            EmptyClipboard().map_err(|e| format!("couldn't empty the clipboard: {e}"))?;
            for (format, bytes) in items {
                let format = format.unwrap_or_else(|| RegisterClipboardFormatW(w!("PNG")));
                if format != 0 && !bytes.is_empty() {
                    put(format, &bytes)?;
                }
            }
            // File Explorer copies the file rather than moving it.
            let effect = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            if effect != 0 {
                put(effect, &1u32.to_le_bytes())?;
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        r
    }
}

/// Another app may hold the clipboard for a moment: try for about half a
/// second.
unsafe fn open() -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..10 {
        match unsafe { OpenClipboard(None) } {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!("the clipboard is busy: {last}"))
}

/// Hands `bytes` to the clipboard as `format`; the clipboard owns the memory
/// once this succeeds.
unsafe fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
    let mem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }.map_err(|e| format!("out of memory: {e}"))?;
    let dst = unsafe { GlobalLock(mem) } as *mut u8;
    if dst.is_null() {
        let _ = unsafe { GlobalFree(Some(mem)) };
        return Err("out of memory".into());
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        let _ = GlobalUnlock(mem);
    }
    if let Err(e) = unsafe { SetClipboardData(format, Some(HANDLE(mem.0))) } {
        let _ = unsafe { GlobalFree(Some(mem)) };
        return Err(format!("couldn't copy to the clipboard: {e}"));
    }
    Ok(())
}

/// A device-independent bitmap: a 40-byte header, then the rows bottom
/// first, 4 bytes a pixel.
pub fn dib(bgra: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return Vec::new();
    }
    let row = w * 4;
    let mut out = Vec::with_capacity(40 + row * h);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes()); // positive: bottom-up
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((row * h) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]); // resolution and palette: none
    for y in (0..h).rev() {
        out.extend_from_slice(&bgra[y * row..][..row]);
    }
    out
}

/// A file list with one file: the DROPFILES header, then the wide path,
/// ended by two zeros.
pub fn hdrop(path: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes()); // where the list starts
    out.extend_from_slice(&[0; 12]); // drop point and fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // wide characters
    for u in path.encode_utf16().chain([0, 0]) {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

/// Wide text ended by a zero.
pub fn text(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bitmap_is_bottom_up() {
        // 2×2: top row red, bottom row blue.
        let px = [0, 0, 255, 255, 0, 0, 255, 255, 255, 0, 0, 255, 255, 0, 0, 255];
        let d = dib(&px, 2, 2);
        assert_eq!(d.len(), 40 + 16);
        assert_eq!(&d[40..44], &[255, 0, 0, 255], "bottom row first");
        assert_eq!(&d[48..52], &[0, 0, 255, 255]);
        assert!(dib(&px, 3, 3).is_empty());
    }

    #[test]
    fn the_file_list_names_the_file() {
        let d = hdrop("C:\\a.png");
        assert_eq!(u32::from_le_bytes(d[..4].try_into().unwrap()), 20);
        assert_eq!(u32::from_le_bytes(d[16..20].try_into().unwrap()), 1);
        let chars: Vec<u16> = d[20..].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(String::from_utf16(&chars[..chars.len() - 2]).unwrap(), "C:\\a.png");
        assert_eq!(&chars[chars.len() - 2..], &[0, 0]);
        assert_eq!(text("ab"), vec![b'a', 0, b'b', 0, 0, 0]);
    }
}
