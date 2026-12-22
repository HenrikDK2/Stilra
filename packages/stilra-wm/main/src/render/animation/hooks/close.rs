use super::{Event, Ghost, Path, State, ZOOM, window};

/// Maximum lazy texture size read back synchronously on the main thread for close animations.
const MAX_SYNC_CLOSE_READBACK_BYTES: usize = 256 * 1024;

impl State {
    /// Keeps a closing window's last buffer for the close animation. Call
    /// before the surface drops its pixels.
    pub(crate) fn animate_close(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let id = surface.id;

        self.render.anim.tracks.retain(|track| track.id != id);

        // The closing snapshot owns the pixels. Stop drawing the live surface
        // at its last animated position, even when it closes without a snapshot.
        if let Some(visual) = surface.visual.take() {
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
        let Some(base) = surface.rect.filter(|_| eligible) else {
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
        if self
            .capture
            .exclude
            .mode(&self.surfaces[index], &self.surfaces)
            .is_some()
        {
            return;
        }

        // The renderer keeps the image it already has. Only a small one may be read back:
        // a multi-megabyte synchronous readback would stall the event loop.
        let textured = self.keep_closing_texture(index);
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

        let path = Path::Zoom {
            from: 1.0,
            to: ZOOM,
            fade_in: false,
            base: Some(base),
        };

        let ghost = if textured {
            Ghost::textured(surface, clock, path)
        } else {
            Ghost::take(surface, clock, path)
        };
        self.render.anim.ghosts.push(ghost);
        self.trace.push(Event::Animation("close", id, true));
    }

    /// Moves the texture of a texture-only window to its closing snapshot. An earlier
    /// snapshot of the same window still animating keeps its own image instead.
    fn keep_closing_texture(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let id = surface.id;

        if !surface.image.upload.lazy
            || surface.image.hdr.is_some()
            || surface.image.ten_bit
            || surface.image.w <= 0
            || surface.image.h <= 0
            || self.render.anim.ghosts.iter().any(|ghost| ghost.id == id)
        {
            return false;
        }

        self.render
            .gpu
            .as_mut()
            .is_some_and(|gpu| gpu.keep_closing_texture(id))
    }

    /// The renderer that holds these snapshots goes away.
    pub(crate) fn drop_textured_ghosts(&mut self) {
        self.render.anim.ghosts.retain(|ghost| !ghost.textured);
    }
}
