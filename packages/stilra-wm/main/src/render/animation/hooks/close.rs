use super::Event;
use super::Ghost;
use super::State;
use super::window;
use crate::animation::Visual;
use crate::capture::ApplyExclusions as _;
use crate::commit::lazy_leave::LazyLeaveStateOps as _;
use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;

/// Maximum lazy texture size read back synchronously on the main thread for close animations.
const MAX_SYNC_CLOSE_READBACK_BYTES: usize = 256 * 1024;

/// Hooks close behaviour of the compositor.
pub(crate) trait HooksCloseState {
    /// Keeps a closing window's last buffer for the close animation. Call
    /// before the surface drops its pixels.
    fn animate_close(&mut self, index: usize);
    /// Moves the texture of a texture-only window to its closing snapshot. An earlier
    /// snapshot of the same window still animating keeps its own image instead.
    fn keep_closing_texture(&mut self, index: usize, snapshot: u32) -> bool;
    /// The renderer that holds these snapshots goes away.
    fn drop_textured_ghosts(&mut self);
}

impl HooksCloseState for State {
    fn animate_close(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let id = surface.id;

        self.render.anim.tracks.retain(|track| track.id != id);

        // The closing snapshot owns the pixels. Stop drawing the live surface
        // at its last animated position, even when it closes without a snapshot.
        let last = surface.visual.take();
        if let Some(visual) = last {
            self.dirty.window(surface, visual.tile, visual.visible());
        }

        let excluded = self.capture.exclude.hides(id)
            || self
                .capture
                .exclude
                .mode(&self.surfaces[index], &self.surfaces)
                .is_some();
        let surface = &self.surfaces[index];
        let eligible = window(surface)
            && surface.held.is_none()
            && !self.model.fullscreen(id)
            && !excluded
            && self.drag.as_ref().is_none_or(|drag| drag.id != id);

        let mut decision = stilra_trace::profile::span!(
            "close-decision",
            [
                id.into(),
                surface.commit_generation,
                u64::from(surface.image.upload.lazy),
                u64::from(surface.rect.is_some()) + 1
            ]
        );
        let Some(base) = surface
            .rect
            .or(last.map(|last| last.base))
            .filter(|_| eligible)
        else {
            return;
        };

        let now = stilra_sys::time::monotonic_ns();

        // Checked first: with animations off nothing reads the pixels back.
        if self
            .render
            .anim
            .clock(self.render.anim.settings.close, now)
            .is_none()
        {
            if let Some(span) = &mut decision {
                span.set_arg(3, 4);
            }
            return;
        }

        if let Some(span) = &mut decision {
            span.set_arg(3, 3);
        }

        let Some(snapshot) = self.render.anim.reserve_snapshot() else {
            return;
        };

        // Keep the existing texture when possible. A large synchronous
        // readback would stall the event loop.
        let textured = self.keep_closing_texture(index, snapshot);
        let surface = &self.surfaces[index];
        if surface.image.upload.lazy && !textured {
            let bytes = (surface.image.w.max(0) as usize)
                .saturating_mul(surface.image.h.max(0) as usize)
                .saturating_mul(4);
            if bytes > MAX_SYNC_CLOSE_READBACK_BYTES {
                return;
            }
        }

        if !textured {
            self.materialize_pixels(index, crate::profile::storage::Read::Close);
            self.surfaces[index].materialize_scaled_pixels();
        }
        // The animation starts once the snapshot exists: reading a textured-only
        // window's pixels back takes time that must not come out of its close animation.
        let now = stilra_sys::time::monotonic_ns();

        let Some(clock) = self.render.anim.clock(self.render.anim.settings.close, now) else {
            return;
        };

        let surface = &mut self.surfaces[index];

        if !textured && !crate::render::animated::Picture::of(surface, base).complete() {
            return;
        }

        let start = last.unwrap_or(Visual {
            tile: base,
            base,
            opacity: 100,
            stretch: false,
            clip: None,
        });
        let ghost = Ghost::take(
            surface,
            clock,
            start,
            snapshot,
            textured,
            self.render.effects_enabled,
        );
        self.render.anim.ghosts.push(ghost);
        self.dirty.add(start.visible());
        self.trace.push(Event::Animation("close", id, true));
    }

    fn keep_closing_texture(&mut self, index: usize, snapshot: u32) -> bool {
        let surface = &self.surfaces[index];
        let id = surface.id;

        if !surface.image.upload.lazy
            || surface.image.hdr.is_some()
            || surface.image.ten_bit
            || surface.image.w <= 0
            || surface.image.h <= 0
        {
            return false;
        }

        self.render
            .gpu
            .as_mut()
            .is_some_and(|gpu| gpu.keep_closing_texture(id, snapshot))
    }

    #[inline]
    fn drop_textured_ghosts(&mut self) {
        self.render.anim.ghosts.retain(|ghost| !ghost.textured);
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn closing_reuses_the_last_animated_geometry_and_all_opacity_factors() {
    use crate::state::PixelStorage;
    use wm_core::layout::Rect;

    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.render.effects_enabled = true;
    state.render.anim.settings.enabled = true;
    let base = Rect::new(4, 8, 41, 37);
    let last = Visual {
        base,
        tile: Rect::new(26, 16, 29, 21),
        opacity: 60,
        clip: Some(Rect::new(0, 0, 50, 64)),
        stretch: true,
    };

    let surface = &mut state.surfaces[1];
    surface.x.window = Some(77);
    surface.mapped = true;
    surface.rect = Some(base);
    surface.visual = Some(last);
    surface.image.w = base.w;
    surface.image.h = base.h;
    surface.image.pixels = PixelStorage::new((base.w * base.h * 4) as usize);
    surface.material.effects.opacity = 70;
    surface.hints.alpha_modifier.apply(u32::MAX / 2);

    state.animate_close(1);
    let snapshot = state.render.anim.ghosts.last().unwrap();
    assert_eq!(snapshot.drawn, Some(last));
    assert_eq!(snapshot.visual(0.), last);
    assert_eq!(snapshot.visual(0.5).opacity, 30);
    assert!((snapshot.opacity(0.6) - 0.21).abs() < 0.0001);
    assert!(state.surfaces[1].visual.is_none());
}
