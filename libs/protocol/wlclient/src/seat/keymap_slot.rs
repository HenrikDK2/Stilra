//! The seat's keymap, compiled on a worker so it stays off the first frame's path.
//!
//! The compositor sends `wl_keyboard.keymap` during the startup roundtrip, before the
//! app draws. Compiling it (and the keysym tables on first use) costs a few
//! milliseconds; the first key, modifier or repeat query waits for the worker instead.

use std::{sync::Arc, thread::JoinHandle};

use stilra_keymap::Keymap;

#[derive(Default)]
pub(super) enum KeymapSlot {
    #[default]
    Empty,
    Compiling(JoinHandle<Option<Keymap>>),
    Ready(Keymap),
}

impl KeymapSlot {
    /// Compile `bytes` on a worker, or here when no thread can start.
    pub(super) fn compile(bytes: Vec<u8>) -> Self {
        // opt-switch: owner=startup since=2026-12-16
        if stilra_sys::opt!("keymap-worker") {
            stilra_sys::opt_active!("keymap-worker");
            let bytes: Arc<[u8]> = bytes.into();
            let shared = bytes.clone();
            let worker = std::thread::Builder::new().name("keymap".into());

            return match worker.spawn(move || compile(&shared)) {
                Ok(handle) => Self::Compiling(handle),
                Err(error) => {
                    stilra_log::debug!("seat", "keymap worker unavailable: {error}");
                    Self::from(compile(&bytes))
                }
            };
        }

        Self::from(compile(&bytes))
    }

    /// The compiled keymap, waiting for the worker the first time.
    pub(super) fn get(&mut self) -> Option<&Keymap> {
        if let Self::Compiling(_) = self
            && let Self::Compiling(handle) = std::mem::take(self)
        {
            *self = Self::from(handle.join().ok().flatten());
        }

        match self {
            Self::Ready(keymap) => Some(keymap),
            _ => None,
        }
    }
}

impl From<Option<Keymap>> for KeymapSlot {
    fn from(keymap: Option<Keymap>) -> Self {
        keymap.map_or(Self::Empty, Self::Ready)
    }
}

/// Include-based keymaps (test keyboards) do not compile here: use wm's own US layout.
fn compile(bytes: &[u8]) -> Option<Keymap> {
    Keymap::from_bytes(bytes)
        .ok()
        .filter(|keymap| keymap.group_count() > 0)
        .or_else(|| Keymap::parse(stilra_keymap::US_XKB).ok())
}
