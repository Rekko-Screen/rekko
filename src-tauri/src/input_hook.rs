//! Watching the mouse and the keyboard while recording (cursor halo, click
//! ripples, shortcut captions, automatic zoom).
//!
//! One thread installs low-level mouse and keyboard hooks and runs a timer.
//! The hooks only note what happened (button presses, key presses with the
//! modifiers held); the handler runs on the same thread after the hook has
//! returned, so the mouse and keyboard never wait on the recorder. Key
//! presses are turned into shortcut names or "typing" by `keys::press`:
//! what is typed is never kept.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KillTimer, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
    HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
};

use crate::keys::Mods;

/// Something the user did.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// A mouse button went down at `x, y` (desktop pixels).
    Click { x: i32, y: i32, right: bool },
    /// A key went down (not a held key repeating).
    Key { code: u32, mods: Mods },
    /// The mouse moved to `x, y` (desktop pixels); only when `Watcher`
    /// was asked for moves.
    Move { x: i32, y: i32 },
    /// The mouse wheel turned.
    Wheel,
}

/// Moves are passed on (for the smooth cursor).
static MOVES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Moves closer together than this are skipped (about 250 a second at most).
const MOVE_GAP: std::time::Duration = std::time::Duration::from_millis(4);

thread_local! {
    static QUEUE: RefCell<Vec<(Instant, Input)>> = const { RefCell::new(Vec::new()) };
    /// Keys being held, so auto-repeat counts once.
    static HELD: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

fn held(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let input = Input::Click { x: info.pt.x, y: info.pt.y, right: msg == WM_RBUTTONDOWN };
            QUEUE.with(|q| q.borrow_mut().push((Instant::now(), input)));
        } else if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
            QUEUE.with(|q| q.borrow_mut().push((Instant::now(), Input::Wheel)));
        } else if msg == WM_MOUSEMOVE && MOVES.load(std::sync::atomic::Ordering::Relaxed) {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let now = Instant::now();
            QUEUE.with(|q| {
                let mut q = q.borrow_mut();
                let recent = q.iter().rev().find(|e| matches!(e.1, Input::Move { .. })).is_some_and(|e| now.duration_since(e.0) < MOVE_GAP);
                if !recent && q.len() < 4096 {
                    q.push((now, Input::Move { x: info.pt.x, y: info.pt.y }));
                }
            });
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = info.vkCode;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let repeat = HELD.with(|h| {
                let mut h = h.borrow_mut();
                // Forget keys whose release was missed (e.g. another
                // program took the keyboard).
                h.retain(|&k| k == vk || held(k as u16));
                if h.contains(&vk) {
                    true
                } else {
                    if h.len() < 32 {
                        h.push(vk);
                    }
                    false
                }
            });
            if !repeat {
                let mods = Mods {
                    ctrl: held(VK_CONTROL.0),
                    alt: held(VK_MENU.0) || (msg == WM_SYSKEYDOWN && (info.flags.0 & 0x20) != 0),
                    shift: held(VK_SHIFT.0),
                    win: held(VK_LWIN.0) || held(VK_RWIN.0),
                };
                QUEUE.with(|q| q.borrow_mut().push((Instant::now(), Input::Key { code: vk, mods })));
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            HELD.with(|h| h.borrow_mut().retain(|&k| k != vk));
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// The watching thread. Dropping it stops the thread and removes the hooks.
pub struct Watcher {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl Watcher {
    /// Starts watching. `handler` gets each input (with when it happened)
    /// and, every `every_ms`, a `None` tick. `keyboard` adds the keyboard
    /// hook (the mouse is always watched).
    pub fn start(
        keyboard: bool,
        moves: bool,
        every_ms: u32,
        mut handler: impl FnMut(Option<(Instant, Input)>) + Send + 'static,
    ) -> Result<Watcher, String> {
        MOVES.store(moves, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = mpsc::channel::<Result<u32, String>>();
        let handle = std::thread::Builder::new()
            .name("rekko-input".into())
            .spawn(move || unsafe {
                // Cursor and caret positions in real pixels on every screen.
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let mouse = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = tx.send(Err(format!("mouse hook: {e}")));
                        return;
                    }
                };
                let keys: Option<HHOOK> =
                    if keyboard { SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), None, 0).ok() } else { None };
                if keyboard && keys.is_none() {
                    log::warn!("keyboard hook could not be installed: shortcuts and typing are not watched");
                }
                let timer = SetTimer(None, 0, every_ms.max(10), None);
                let _ = tx.send(Ok(GetCurrentThreadId()));
                let mut msg = MSG::default();
                loop {
                    let r = GetMessageW(&mut msg, None, 0, 0);
                    if r.0 <= 0 {
                        break;
                    }
                    let inputs = QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()));
                    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        for i in inputs {
                            handler(Some(i));
                        }
                        if msg.message == WM_TIMER {
                            handler(None);
                        }
                    }));
                    if caught.is_err() {
                        log::error!("input watcher failed; stopping it");
                        break;
                    }
                }
                let _ = KillTimer(None, timer);
                if let Some(k) = keys {
                    let _ = UnhookWindowsHookEx(k);
                }
                let _ = UnhookWindowsHookEx(mouse);
            })
            .map_err(|e| e.to_string())?;
        match rx.recv() {
            Ok(Ok(thread_id)) => Ok(Watcher { thread_id, handle: Some(handle) }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                let _ = handle.join();
                Err("input watcher did not start".into())
            }
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(h) = self.handle.take() {
            // Not from the watching thread itself (the handler owns no
            // watcher, so this can't happen, but never deadlock on it).
            if h.thread().id() != std::thread::current().id() {
                let _ = h.join();
            }
        }
    }
}
