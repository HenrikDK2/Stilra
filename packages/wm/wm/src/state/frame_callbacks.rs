use super::State;

impl State {
    pub fn pending_callbacks(&self) -> bool {
        self.dma_release.pending()
            // Running animations advance on the frame clock.
            || self.anim.active()
            || self.night.fading()
            || self.idle.veil.fading()
            || self
                .surfaces
                .iter()
                .filter(|surface| surface.rect.is_some())
                .any(|surface| surface.timing.ready
                    || surface.committed_callbacks > 0
                    || surface.ready_feedback())
    }

    pub fn callbacks(&mut self, headless_hz: Option<u32>) {
        let _callbacks = stilra_trace::profile::span!("frame-callbacks");
        let frame =
            crate::handlers::presentation::Frame::software(&mut self.presentation_seq, headless_hz);
        let now = (frame.ns / 1_000_000) as u32;

        if headless_hz.is_some() {
            self.submit_feedback();
        }

        for s in &mut self.surfaces {
            frame.complete_on(s, &self.wl_outputs, s.output, &mut self.trace);

            if s.rect.is_some() {
                for cb in s
                    .callbacks
                    .drain(..std::mem::take(&mut s.committed_callbacks))
                {
                    cb.done(now)
                }
            }
        }
    }
}
