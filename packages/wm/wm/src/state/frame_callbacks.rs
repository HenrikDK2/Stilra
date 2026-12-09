use super::{State, Surface};
use wm_core::layout::Rect;

impl State {
    pub fn pending_callbacks(&self) -> bool {
        let hidden = self.occluded_ids();

        self.dma_release.pending()
            // Running animations advance on the frame clock.
            || self.anim.active()
            || self.night.fading()
            || self.idle.veil.fading()
            || self
                .surfaces
                .iter()
                .any(|surface| {
                    if surface.rect.is_some() {
                        surface.timing.ready
                            || surface.committed_callbacks > 0 && !hidden.contains(&surface.id)
                            || surface.ready_feedback()
                    } else {
                        self.anim.overview.visible()
                            && surface.mapped
                            && surface.committed_callbacks > 0
                    }
                })
    }

    /// Ids of surfaces with frame callbacks waiting that nothing of can show: opaque
    /// surfaces above cover their whole image. A throttled surface gets its callbacks on
    /// the frame that uncovers it, because uncovering is damage. Partially visible,
    /// captured, animated and translucent-covered surfaces keep their callbacks.
    pub(crate) fn occluded_ids(&self) -> Vec<u32> {
        if self.anim.moving() || self.anim.active() {
            return Vec::new();
        }

        self.surfaces
            .iter()
            .filter(|surface| surface.rect.is_some() && surface.committed_callbacks > 0)
            .filter(|surface| self.occluded(surface))
            .map(|surface| surface.id)
            .collect()
    }

    fn occluded(&self, target: &Surface) -> bool {
        if target.visual.is_some()
            || self.capture.watches_surface(target.id)
            || self.capture.exclude.hides(target.id)
            || self.overlay_shows(target.id)
        {
            return false;
        }

        let image = target.buffer_rect().clip(target.content());
        let image = image.clip(self.bounds());

        if image.w <= 0 || image.h <= 0 {
            return false;
        }

        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds: self.bounds(),
            background: self.desktop_pixel(),
            pixel_pool: None,
        };

        let mut open: Vec<Rect> = vec![image];
        let mut next = Vec::new();

        for above in scene
            .ordered()
            .skip_while(|surface| surface.id != target.id)
            .skip(1)
        {
            let Some(cover) =
                crate::render::visibility::occluder(self, above, image, self.effects_enabled)
            else {
                continue;
            };

            next.clear();

            for piece in &open {
                next.extend(piece.subtract(cover));
            }

            std::mem::swap(&mut open, &mut next);

            if open.is_empty() {
                return true;
            }
        }

        false
    }

    pub fn callbacks(&mut self, headless_hz: Option<u32>) {
        // arg1 is `callbacks-throttled`: callbacks held back this tick (hidden surfaces).
        let mut callbacks = stilra_trace::profile::span!("frame-callbacks");
        let mut throttled = 0_u64;
        let frame =
            crate::handlers::presentation::Frame::software(&mut self.presentation_seq, headless_hz);
        let now = (frame.ns / 1_000_000) as u32;
        let overview = self.anim.overview.visible();

        if headless_hz.is_some() {
            self.submit_feedback();
        }

        let hidden = self.occluded_ids();

        for s in &mut self.surfaces {
            frame.complete_on(s, &self.wl_outputs, s.output, &mut self.trace);

            if (s.rect.is_some() && !hidden.contains(&s.id)) || overview && s.mapped {
                for cb in s
                    .callbacks
                    .drain(..std::mem::take(&mut s.committed_callbacks))
                {
                    cb.done(now)
                }
            } else {
                throttled += s.committed_callbacks as u64;
            }
        }

        if let Some(span) = &mut callbacks {
            span.set_arg(1, throttled);
        }
    }
}
