//! The fades that reveal a new scene across login, lock and unlock.

pub mod start;

use super::{Animations, Clock};
use start::Start;
use stilra_color::Rgba;
use wm_core_api::layout::Rect;

pub enum Target {
    LockSurface(u32),
    DesktopOutput(u32),
}

/// An output's blank fill on entry or its readability scrim on return.
pub struct Reveal {
    pub target: Target,
    pub rect: Rect,
    pub clock: Clock,
    pub from: Rgba,
    pub alpha: u8,
    pub start: Start,
}

/// Opacity fade of one panel layer surface across login or unlock.
pub struct PanelFade {
    pub id: u32,
    pub clock: Clock,
    pub start: Start,
}

impl Reveal {
    pub fn new(target: Target, rect: Rect, clock: Clock, from: Rgba) -> Self {
        Self {
            target,
            rect,
            clock,
            from,
            alpha: from.alpha,
            start: Start::Running,
        }
    }
}

impl Animations {
    pub fn session_shades(&self, damage: Rect) -> impl Iterator<Item = (Rect, Rgba)> {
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
    pub fn reveal_lock(
        &mut self,
        surface: &crate::Surface,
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
