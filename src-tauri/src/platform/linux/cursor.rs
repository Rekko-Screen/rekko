//! The mouse pointer on X11: screen pictures from X11 leave it out, so Rekko
//! draws it in (or keeps its places for the smooth cursor). XFixes gives the
//! pointer's picture, its hot spot and where it is, in one call.

use x11rb::connection::Connection;
use x11rb::protocol::xfixes::ConnectionExt as _;

pub use crate::platform::posix::Pointer;

pub struct Cursor {
    conn: x11rb::rust_connection::RustConnection,
    last: Option<(u32, std::sync::Arc<Vec<u8>>)>,
}

impl Cursor {
    pub fn open() -> Option<Cursor> {
        if super::is_wayland() {
            return None;
        }
        let (conn, _) = x11rb::connect(None).ok()?;
        conn.xfixes_query_version(5, 0).ok()?.reply().ok()?;
        let _ = conn.flush();
        Some(Cursor { conn, last: None })
    }

    pub fn read(&mut self) -> Option<Pointer> {
        let r = self.conn.xfixes_get_cursor_image().ok()?.reply().ok()?;
        let rgba = match &self.last {
            Some((serial, px)) if *serial == r.cursor_serial => px.clone(),
            _ => {
                let mut px = Vec::with_capacity(r.cursor_image.len() * 4);
                for argb in &r.cursor_image {
                    let a = (argb >> 24) & 0xff;
                    let un = |c: u32| if a == 0 { 0 } else { ((c * 255 + a / 2) / a).min(255) as u8 };
                    px.extend_from_slice(&[un((argb >> 16) & 0xff), un((argb >> 8) & 0xff), un(argb & 0xff), a as u8]);
                }
                let px = std::sync::Arc::new(px);
                self.last = Some((r.cursor_serial, px.clone()));
                px
            }
        };
        Some(Pointer {
            x: r.x as i32,
            y: r.y as i32,
            hot_x: r.xhot as u32,
            hot_y: r.yhot as u32,
            width: r.width as u32,
            height: r.height as u32,
            rgba,
            serial: r.cursor_serial,
        })
    }
}
