//! One shared camera for the live preview and the recorder.
//!
//! Windows cameras usually can't be opened twice, so everyone who needs the
//! camera asks the hub. The hub keeps only a weak reference: each user holds
//! an `Arc` to the running camera, and when the last user lets go the camera
//! is dropped and stops at once (the camera light goes off). Pure code, so the
//! sharing rules are tested on any OS; `camera.rs` plugs the real camera in.

use std::sync::{Arc, Weak};

use parking_lot::Mutex;

/// What the hub needs to know about a running device.
pub trait Device: Send + Sync {
    /// Still delivering pictures (it hasn't failed or stopped).
    fn alive(&self) -> bool;
    /// The device id it was opened with, once resolved (`None`: unknown).
    fn resolved_id(&self) -> Option<&str>;
}

struct Entry<T> {
    /// The id it was asked for (`None` = the first camera).
    key: Option<String>,
    device: Weak<T>,
}

pub struct Hub<T> {
    slot: Mutex<Option<Entry<T>>>,
}

impl<T: Device> Hub<T> {
    pub const fn new() -> Self {
        Self { slot: Mutex::new(None) }
    }

    fn matches(entry: &Entry<T>, device: &T, key: &Option<String>) -> bool {
        entry.key == *key || key.as_deref().is_some_and(|k| device.resolved_id() == Some(k))
    }

    /// The running device for `key`, if someone already has it open.
    pub fn running(&self, key: &Option<String>) -> Option<Arc<T>> {
        let slot = self.slot.lock();
        let entry = slot.as_ref()?;
        let device = entry.device.upgrade()?;
        (device.alive() && Self::matches(entry, &device, key)).then_some(device)
    }

    /// Shares the running device for `key`, or opens it with `open`. The lock
    /// is held while opening, so two users never open the camera at once.
    pub fn acquire<E>(
        &self,
        key: Option<String>,
        open: impl FnOnce(Option<String>) -> Result<T, E>,
    ) -> Result<Arc<T>, E> {
        let mut slot = self.slot.lock();
        if let Some(entry) = slot.as_ref() {
            if let Some(device) = entry.device.upgrade() {
                if device.alive() && Self::matches(entry, &device, &key) {
                    return Ok(device);
                }
            }
        }
        let device = Arc::new(open(key.clone())?);
        *slot = Some(Entry { key, device: Arc::downgrade(&device) });
        Ok(device)
    }
}

impl<T: Device> Default for Hub<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct Fake {
        id: String,
        alive: AtomicBool,
        dropped: Arc<AtomicBool>,
    }
    impl Device for Fake {
        fn alive(&self) -> bool {
            self.alive.load(Ordering::SeqCst)
        }
        fn resolved_id(&self) -> Option<&str> {
            Some(&self.id)
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    fn opener<'a>(
        dropped: &'a Arc<AtomicBool>,
        opened: &'a AtomicUsize,
    ) -> impl FnOnce(Option<String>) -> Result<Fake, String> + 'a {
        move |key| {
            opened.fetch_add(1, Ordering::SeqCst);
            Ok(Fake {
                id: key.unwrap_or_else(|| "cam-1".into()),
                alive: AtomicBool::new(true),
                dropped: dropped.clone(),
            })
        }
    }

    #[test]
    fn users_share_one_device_and_last_one_closes_it() {
        let hub = Hub::<Fake>::new();
        let dropped = Arc::new(AtomicBool::new(false));
        let opened = AtomicUsize::new(0);
        let preview = hub.acquire(None, opener(&dropped, &opened)).unwrap();
        let recorder = hub.acquire(None, opener(&dropped, &opened)).unwrap();
        assert!(Arc::ptr_eq(&preview, &recorder));
        assert_eq!(opened.load(Ordering::SeqCst), 1);
        // The recording ends: the preview keeps the camera.
        drop(recorder);
        assert!(!dropped.load(Ordering::SeqCst));
        assert!(hub.running(&None).is_some());
        // The preview goes away too: the camera closes.
        drop(preview);
        assert!(dropped.load(Ordering::SeqCst));
        assert!(hub.running(&None).is_none());
    }

    #[test]
    fn resolved_id_matches_and_other_devices_reopen() {
        let hub = Hub::<Fake>::new();
        let dropped = Arc::new(AtomicBool::new(false));
        let opened = AtomicUsize::new(0);
        let first = hub.acquire(Some("a".into()), opener(&dropped, &opened)).unwrap();
        // Asked by key or by resolved id: same device.
        assert!(Arc::ptr_eq(&first, &hub.running(&Some("a".into())).unwrap()));
        let other = hub.acquire(Some("b".into()), opener(&dropped, &opened)).unwrap();
        assert!(!Arc::ptr_eq(&first, &other));
        assert!(hub.running(&Some("a".into())).is_none());
    }

    #[test]
    fn failed_device_is_replaced_and_errors_pass_through() {
        let hub = Hub::<Fake>::new();
        let dropped = Arc::new(AtomicBool::new(false));
        let opened = AtomicUsize::new(0);
        let first = hub.acquire(None, opener(&dropped, &opened)).unwrap();
        first.alive.store(false, Ordering::SeqCst);
        assert!(hub.running(&None).is_none());
        let second = hub.acquire(None, opener(&dropped, &opened)).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        let err = hub.acquire(Some("x".into()), |_| Err::<Fake, _>("busy")).err();
        assert_eq!(err, Some("busy"));
        // A failed open leaves the running device in place.
        assert!(Arc::ptr_eq(&second, &hub.running(&None).unwrap()));
    }
}
