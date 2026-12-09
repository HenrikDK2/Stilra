//! Background loading of system fallback faces and the wakes that announce it.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use stilra_font::{Font, FontIndex};

pub(super) enum Prewarm {
    Idle,
    Running(Receiver<Warm>),
    /// Explicit font files stay alone.
    Off,
}

pub(super) struct Warm {
    pub(super) index: FontIndex,
    pub(super) body: Vec<Font>,
    pub(super) mono: Vec<Font>,
}

pub(super) type Wake = Arc<dyn Fn() + Send + Sync>;

static DEFAULT_READY: Mutex<Vec<Wake>> = Mutex::new(Vec::new());

/// Adds a wake that every `Text` calls from its worker when fallback faces are ready,
/// unless it has its own from `Text::set_fonts_ready`. Each host runtime adds one.
pub fn add_default_fonts_ready(wake: impl Fn() + Send + Sync + 'static) {
    if let Ok(mut wakes) = DEFAULT_READY.lock() {
        wakes.push(Arc::new(wake));
    }
}

pub(super) fn default_ready() -> Option<Wake> {
    let wakes = DEFAULT_READY.lock().ok()?.clone();

    (!wakes.is_empty()).then(|| -> Wake { Arc::new(move || wakes.iter().for_each(|wake| wake())) })
}
