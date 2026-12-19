use super::color::PROBES;

#[derive(Default)]
pub(super) struct FlipState {
    pub(super) shown: usize,
    pub(super) generation: u64,
    /// Output codes of [`PROBES`] the shown sprite was encoded for; `None` is raw SDR.
    encoded: Option<[u32; PROBES.len()]>,
    /// Next buffer staged for the in-flight atomic commit, applied on commit success.
    pending: Option<(usize, u64, Option<[u32; PROBES.len()]>)>,
}

impl FlipState {
    pub(super) fn stage(
        &mut self,
        generation: u64,
        key: Option<[u32; PROBES.len()]>,
    ) -> Option<usize> {
        if generation == self.generation && key == self.encoded {
            self.pending = None;
            return None;
        }

        let hidden = self.shown ^ 1;
        self.pending = Some((hidden, generation, key));
        Some(hidden)
    }

    pub(super) fn committed(&mut self, ok: bool) {
        if let Some((hidden, generation, key)) = self.pending.take()
            && ok
        {
            self.shown = hidden;
            self.generation = generation;
            self.encoded = key;
        }
    }
}

pub(super) fn commit_plane_visibility(
    visible: &mut bool,
    pending_visible: &mut Option<bool>,
    flip_stale: &mut bool,
    ok: bool,
    bypassed_flip: bool,
) {
    if ok {
        if let Some(next) = pending_visible.take() {
            *visible = next;
        }
        *flip_stale = bypassed_flip;
    } else {
        *pending_visible = None;
        *flip_stale = true;
    }
}
