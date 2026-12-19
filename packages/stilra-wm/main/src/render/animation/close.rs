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
                u64::from(surface.lazy),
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

        // Avoid stalling the event loop with a multi-megabyte sync GPU readback on close.
        let surface = &self.surfaces[index];
        if surface.lazy {
            let bytes = (surface.image_w.max(0) as usize)
                .saturating_mul(surface.image_h.max(0) as usize)
                .saturating_mul(4);
            if bytes > MAX_SYNC_CLOSE_READBACK_BYTES {
                return;
            }
        }

        self.materialize_pixels(index, crate::profile::storage::Read::Close);
        let surface = &mut self.surfaces[index];
        surface.materialize_scaled_pixels();
        // The animation starts once the snapshot exists: reading a textured-only
        // window's pixels back takes time that must not come out of its close animation.
        let now = stilra_sys::time::monotonic_ns();

        let Some(clock) = self.render.anim.clock(self.render.anim.settings.close, now) else {
            return;
        };

        let surface = &mut self.surfaces[index];

        if !crate::render::animated::Picture::of(surface, base).complete() {
            return;
        }

        let path = Path::Zoom {
            from: 1.0,
            to: ZOOM,
            fade_in: false,
            base: Some(base),
        };

        self.render
            .anim
            .ghosts
            .push(Ghost::take(surface, clock, path));
        self.trace.push(Event::Animation("close", id, true));
    }
}
