//! Background loading of system fallback faces and the wakes that announce it.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, Weak};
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

static DEFAULT_READY: Mutex<Vec<Weak<dyn Fn() + Send + Sync>>> = Mutex::new(Vec::new());

/// Keeps a default fonts-ready wake registered until dropped.
#[must_use = "dropping the guard unregisters the fonts-ready wake"]
pub struct FontsReadyGuard(Option<Wake>);

impl Drop for FontsReadyGuard {
    fn drop(&mut self) {
        // Drop the strong reference first so its weak handle is dead before pruning.
        self.0 = None;
        if let Ok(mut wakes) = DEFAULT_READY.lock() {
            wakes.retain(|wake| wake.strong_count() > 0);
        }
    }
}

/// Adds a wake that every `Text` calls from its worker when fallback faces are ready,
/// unless it has its own from `Text::set_fonts_ready`. Each host runtime adds one and
/// keeps the returned guard alive for its lifetime.
pub fn add_default_fonts_ready(wake: impl Fn() + Send + Sync + 'static) -> FontsReadyGuard {
    let wake: Wake = Arc::new(wake);
    if let Ok(mut wakes) = DEFAULT_READY.lock() {
        wakes.retain(|existing| existing.strong_count() > 0);
        wakes.push(Arc::downgrade(&wake));
    }
    FontsReadyGuard(Some(wake))
}

pub(super) fn default_ready() -> Option<Wake> {
    let mut wakes = DEFAULT_READY.lock().ok()?;
    wakes.retain(|wake| wake.strong_count() > 0);
    let snapshot = wakes.clone();
    drop(wakes);

    (!snapshot.is_empty()).then(|| -> Wake {
        Arc::new(move || {
            for wake in &snapshot {
                if let Some(wake) = wake.upgrade() {
                    wake();
                }
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn dropping_fonts_ready_guard_releases_captured_resource_and_prunes_registry() {
        let hits = Arc::new(AtomicUsize::new(0));
        let resource = Arc::new(());
        let weak_resource = Arc::downgrade(&resource);

        let hits_clone = hits.clone();
        let guard = add_default_fonts_ready(move || {
            let _keep = &resource;
            hits_clone.fetch_add(1, Ordering::SeqCst);
        });

        let wake = default_ready().expect("live guard should register a wake");
        wake();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(weak_resource.strong_count(), 1);

        drop(guard);
        assert_eq!(
            weak_resource.strong_count(),
            0,
            "dropping the guard must release captured resources immediately"
        );

        // Even an already-snapshotted wake must not invoke the dropped callback.
        wake();
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Repeated register/drop cycles must not grow DEFAULT_READY unboundedly.
        for _ in 0..64 {
            let g = add_default_fonts_ready(|| {});
            drop(g);
        }
        let live_after = DEFAULT_READY
            .lock()
            .unwrap()
            .iter()
            .filter(|w| w.strong_count() > 0)
            .count();
        assert_eq!(live_after, 0);
    }
}
