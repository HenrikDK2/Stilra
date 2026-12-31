use stilra_app::ui::{Shapes, Text};
use stilra_sys::time::monotonic_ns;

use files_picker::Picker;

fn trim_caches(
    (text, shapes, dialog_shapes): (&mut Text, &mut Shapes, &mut Shapes),
    (animating, dialog_open): (bool, bool),
    free_dialog: impl FnOnce(),
    release_heap: impl FnOnce(),
) -> bool {
    // Never trim caches mid-scroll or mid-animation.
    if animating {
        return false;
    }

    // PERF: P-files-idle-reclaim
    if !dialog_open {
        free_dialog();
        dialog_shapes.clear_masks();
    }
    text.trim_idle();
    shapes.clear_masks();
    release_heap();
    true
}

use crate::app::window::Visibility;

fn defers_trim(
    visibility: Visibility,
    awaiting_frame: bool,
    motion: impl FnOnce() -> bool,
) -> bool {
    visibility != Visibility::Suspended && (awaiting_frame || motion())
}

pub trait IdleMemoryImpl {
    fn trim_idle_memory(&mut self, now: u64);
    fn reclaim_suspended(&mut self);
}

trait Local {
    fn dialog_open(&self) -> bool;
    fn is_animating(&self, now: u64) -> bool;
    fn reclaim_now(&mut self, now: u64) -> bool;
}

impl<D: files_app_state::Host> Local for files_app_state::App<D> {
    fn dialog_open(&self) -> bool {
        self.window.dialog_card.is_some()
            || self.ops.overlay()
            || self.flash.open()
            || self.picker.as_ref().is_some_and(Picker::modal)
            || self.network.open()
    }

    fn is_animating(&self, now: u64) -> bool {
        defers_trim(self.window.visibility, self.window.awaiting_frame, || {
            self.list.scroller.animating()
                || self.sidebar.scroll_deadline(now).is_some()
                || self.view_toggle.needs_frame()
                || self.pathbar.needs_frame
                || !self.list.size_fades.is_empty()
                || self.ops.overlay_easing(now)
        })
    }

    fn reclaim_now(&mut self, now: u64) -> bool {
        let animating = self.is_animating(now);
        let dialog_open = self.dialog_open();
        let surface = &mut self.window.dialog_surface;
        let trimmed = trim_caches(
            (
                &mut self.text,
                &mut self.window.shapes,
                &mut self.window.dialog_shapes,
            ),
            (animating, dialog_open),
            || {
                if let Some(surface) = surface {
                    surface.free_memory();
                }
            },
            stilra_sys::memory::release_unused_heap,
        );

        if trimmed {
            self.window.target.trim();
            if let Some(viewport) = &mut self.window.viewport {
                viewport.trim();
            }
        }
        trimmed
    }
}

impl<D: files_app_state::Host> IdleMemoryImpl for files_app_state::App<D> {
    /// Reclaims idle buffers, text/shape caches, and glibc heap on quiet `trim_due`.
    /// Postpones while scrolling or animating so active motion never pays re-shaping cost.
    fn trim_idle_memory(&mut self, now: u64) {
        self.services.trim_due = if self.reclaim_now(now) {
            None
        } else {
            Some(now.saturating_add(files_app_state::services::QUIET_NS))
        };
    }

    /// Reclaims idle memory immediately when the compositor suspends the window.
    fn reclaim_suspended(&mut self) {
        let now = monotonic_ns();
        self.services.trim_due = if self.reclaim_now(now) {
            None
        } else {
            Some(now.saturating_add(files_app_state::services::QUIET_NS))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_app::ui::text::Style;

    #[test]
    fn idle_trim_skips_active_motion_and_preserves_open_dialog_surfaces() {
        let mut text = Text::new("sans", "mono");
        let style = Style::new(14, 400);
        let _ = text.measure("hello.zip", style);
        assert!(text.cache_bytes() > 0);
        let mut shapes = Shapes::default();
        let mut dialog_shapes = Shapes::default();

        // Active scroll/animation MUST skip trimming and heap release completely.
        let (mut freed, mut released) = (0usize, 0usize);
        assert!(!trim_caches(
            (&mut text, &mut shapes, &mut dialog_shapes),
            (true, false),
            || freed += 1,
            || released += 1,
        ));
        assert_eq!((freed, released), (0, 0));
        assert!(text.cache_bytes() > 0);

        // Idle with an open dialog trims main text/shapes and releases heap,
        // but MUST NOT free the open dialog surface.
        assert!(trim_caches(
            (&mut text, &mut shapes, &mut dialog_shapes),
            (false, true),
            || freed += 1,
            || released += 1,
        ));
        assert_eq!((freed, released), (0, 1));
        assert_eq!(text.cache_bytes(), 0);

        // Idle with no dialog open frees dialog surface and releases heap.
        let _ = text.measure("after-close.zip", style);
        assert!(text.cache_bytes() > 0);
        assert!(trim_caches(
            (&mut text, &mut shapes, &mut dialog_shapes),
            (false, false),
            || freed += 1,
            || released += 1,
        ));
        assert_eq!((freed, released), (1, 2));
        assert_eq!(text.cache_bytes(), 0);
    }
}

#[test]
fn suspended_window_trims_despite_withheld_frame() {
    assert!(!defers_trim(Visibility::Suspended, true, || true));
    assert!(defers_trim(Visibility::Visible, true, || false));
    assert!(defers_trim(Visibility::Visible, false, || true));
    assert!(!defers_trim(Visibility::Visible, false, || false));
}
