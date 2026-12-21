//! The pointer on macOS: ScreenCaptureKit draws it into the pictures itself
//! (or leaves it out), so Rekko never needs to.

pub use crate::platform::posix::Pointer;

pub struct Cursor;

impl Cursor {
    pub fn open() -> Option<Cursor> {
        None
    }

    pub fn read(&mut self) -> Option<Pointer> {
        None
    }
}
