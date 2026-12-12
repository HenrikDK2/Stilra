//! Reveal only the new scene. A lock transition never owns a client image,
//! and has no say in surface visibility, authentication or input dispatch.

use super::{Animations, Clock};
use crate::state::State;
use stilra_color::Rgba;
use wm_core::layout::Rect;

enum Target {
    LockSurface(u32),
    DesktopOutput(u32),
}

/// An output's blank fill on entry or its readability scrim on return.
pub(super) struct Reveal {
    target: Target,
    rect: Rect,
    clock: Clock,
    from: Rgba,
    alpha: u8,
}

impl Reveal {
    fn new(target: Target, rect: Rect, clock: Clock, from: Rgba) -> Self {
        Self {
            target,
            rect,
            clock,
            from,
            alpha: from.alpha,
        }
    }
}

impl Animations {
    pub(crate) fn session_shades(&self, damage: Rect) -> impl Iterator<Item = (Rect, Rgba)> {
        self.session.iter().map(move |run| {
            let color = Rgba {
                alpha: run.alpha,
                ..run.from
            };
            (run.rect.clip(damage), color)
        })
    }

    /// The client may take time to prepare a wallpaper. Start only once the
    /// lock's first buffer actually maps, independently on each output.
    pub(crate) fn reveal_lock(
        &mut self,
        surface: &crate::state::Surface,
        output: Option<Rect>,
        theme: &stilra_color::Theme,
    ) {
        let Some(rect) = output.filter(|_| surface.rect.is_none()) else {
            return;
        };

        // Remaps before the next frame replace, never stack, the previous fill.
        self.session.retain(|entry| entry.rect != rect);
        if let Some(clock) = self.clock(self.settings.open, stilra_sys::time::monotonic_ns()) {
            let [_, red, green, blue] = theme.desktop_background.premultiplied_argb().to_be_bytes();
            let from = Rgba::opaque(red, green, blue);
            self.session.push(Reveal::new(
                Target::LockSurface(surface.id),
                rect,
                clock,
                from,
            ));
        }
    }
}

impl State {
    /// Called only on an authorized unlock. Use the same scrim as the lock's
    /// wallpaper, including any remaining blank fill on a quick reversal.
    pub(crate) fn reveal_desktop(&mut self) {
        let anim = &mut self.render.anim;
        let entries = std::mem::take(&mut anim.session);
        let Some(clock) = anim.clock(anim.settings.close, stilra_sys::time::monotonic_ns()) else {
            return;
        };

        for output in &self.outputs {
            let rect = output.canvas;
            let mut from = self.theme.lock_scrim;
            if let Some(entry) = entries.iter().find(|entry| entry.rect == rect) {
                from = from.lerp(entry.from, f32::from(entry.alpha) / 255.);
            }

            if from.alpha != 0 {
                anim.session.push(Reveal::new(
                    Target::DesktopOutput(output.id),
                    rect,
                    clock,
                    from,
                ));
            }
        }
    }

    pub(super) fn advance_session(&mut self, now: u64) {
        self.render.anim.session.retain_mut(|run| {
            let visible = match run.target {
                Target::LockSurface(id) => self
                    .surfaces
                    .iter()
                    .any(|s| s.id == id && s.rect == Some(run.rect)),
                Target::DesktopOutput(id) => self
                    .outputs
                    .iter()
                    .any(|o| o.id == id && o.canvas == run.rect),
            };
            let (t, done) = run.clock.progress(now);
            let alpha = (f32::from(run.from.alpha) * (1. - t)).round() as u8;
            if !visible || run.alpha != alpha {
                self.dirty.add(run.rect);
            }

            run.alpha = alpha;
            visible && !done && alpha != 0
        });
    }
}
