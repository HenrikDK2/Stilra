//! Where each wm pool slot is: with the portal, armed in wm, holding a
//! frame waiting for the graph, or in the graph. Slot index equals the
//! PipeWire buffer id (buffers are offered in slot order).
//!
//! Invariants: at most one slot is `Queued` (newest frame wins, the older
//! one goes back to `Free`); a slot is armed only from `Free`.

/// Most slots a pool may have (`wm_share_session_v1.buffer_pool` limit).
pub const MAX_SLOTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    /// Held by the portal; may be armed.
    Free,
    /// `capture` sent; wm fills it on the next damaged compose.
    Armed,
    /// Filled by wm; published at the next cycle.
    Queued,
    /// Published to the graph; the consumer may still read it.
    InGraph,
}

#[derive(Debug)]
pub struct Slots {
    states: [SlotState; MAX_SLOTS],
    count: usize,
    cursor: Option<u32>,
}

impl Slots {
    /// `count` slots, all free. Clamped to [`MAX_SLOTS`].
    pub fn new(count: usize) -> Self {
        Self {
            states: [SlotState::Free; MAX_SLOTS],
            count: count.min(MAX_SLOTS),
            cursor: None,
        }
    }

    /// `count` slots for new graph buffers backed by the same wm pool:
    /// captures still pending in wm stay armed, every other slot is free.
    pub fn reoffered(&self, count: usize, cursor: bool) -> Self {
        let mut next = Self::new(count);

        next.cursor = (cursor && next.count > 1).then(|| (next.count - 1) as u32);

        for index in 0..next.video_count().min(self.video_count()) {
            if self.states[index] == SlotState::Armed {
                next.states[index] = SlotState::Armed;
            }
        }

        next
    }

    pub fn state(&self, slot: u32) -> Option<SlotState> {
        self.states[..self.count].get(slot as usize).copied()
    }

    /// Whether a capture is pending in wm.
    pub fn any_armed(&self) -> bool {
        self.find(SlotState::Armed).is_some()
    }

    /// The frame waiting for the graph.
    pub fn queued(&self) -> Option<u32> {
        self.find(SlotState::Queued)
    }

    /// Every slot is in the graph: nothing can be armed until the
    /// consumer hands a buffer back.
    pub fn all_in_graph(&self) -> bool {
        let states = &self.states[..self.video_count()];

        !states.is_empty() && states.iter().all(|state| *state == SlotState::InGraph)
    }

    /// Marks the first free slot armed and returns it.
    pub fn arm(&mut self) -> Option<u32> {
        let slot = self.states[..self.video_count()]
            .iter()
            .position(|state| *state == SlotState::Free)? as u32;

        self.states[slot as usize] = SlotState::Armed;

        Some(slot)
    }

    /// Marks a free slot queued, for a buffer the portal fills itself.
    pub fn queue_cursor(&mut self) -> Option<u32> {
        let slot = self.cursor?;

        if self.state(slot) != Some(SlotState::Free) {
            return None;
        }

        self.states[slot as usize] = SlotState::Queued;

        Some(slot)
    }

    /// Gives back a queued `slot` that never held a frame.
    pub fn release_queued(&mut self, slot: u32) {
        if self.state(slot) == Some(SlotState::Queued) {
            self.states[slot as usize] = SlotState::Free;
        }
    }

    /// wm filled `slot`. Returns false when it was not armed (a stale
    /// event). An older queued frame goes back to free.
    pub fn filled(&mut self, slot: u32) -> bool {
        if self.state(slot) != Some(SlotState::Armed) {
            return false;
        }

        if let Some(older) = self.queued() {
            self.states[older as usize] = SlotState::Free;
        }

        self.states[slot as usize] = SlotState::Queued;

        true
    }

    /// wm filled armed `slot` with a frame already delivered: it is free
    /// and up to date. Returns false when it was not armed.
    pub fn refreshed(&mut self, slot: u32) -> bool {
        if self.state(slot) != Some(SlotState::Armed) {
            return false;
        }

        self.states[slot as usize] = SlotState::Free;

        true
    }

    /// wm will not fill `slot` (capture_failed).
    pub fn capture_failed(&mut self, slot: u32) {
        if self.state(slot) == Some(SlotState::Armed) {
            self.states[slot as usize] = SlotState::Free;
        }
    }

    /// The queued `slot` went to the graph; `released` came back.
    pub fn published(&mut self, slot: u32, released: Option<u32>) {
        if let Some(released) = released
            && released != slot
            && self.state(released) == Some(SlotState::InGraph)
        {
            self.states[released as usize] = SlotState::Free;
        }

        if self.state(slot) == Some(SlotState::Queued) {
            self.states[slot as usize] = SlotState::InGraph;
        }
    }

    /// The consumer handed `slot` back outside a publish.
    pub fn returned(&mut self, slot: u32) {
        if self.state(slot) == Some(SlotState::InGraph) {
            self.states[slot as usize] = SlotState::Free;
        }
    }

    /// The graph dropped its buffers: everything it held is free again.
    /// Armed slots stay armed in wm.
    pub fn graph_cleared(&mut self) {
        for state in &mut self.states[..self.count] {
            if *state == SlotState::InGraph {
                *state = SlotState::Free;
            }
        }
    }

    fn video_count(&self) -> usize {
        self.cursor.map_or(self.count, |slot| slot as usize)
    }

    fn find(&self, wanted: SlotState) -> Option<u32> {
        self.states[..self.count]
            .iter()
            .position(|state| *state == wanted)
            .map(|index| index as u32)
    }
}

/// Capture rate cap. wm produces at most one frame per compose, so at a
/// cap of output refresh or more a slot stays armed. Below that the next
/// arm waits one cap interval after the last frame, minus half a refresh
/// period, so the first compose after the interval fills it.
#[derive(Debug)]
pub struct Pacer {
    /// Wait after a frame before the next arm; 0 when not throttling.
    hold_ns: u64,
    /// Earliest time of the next arm.
    next_ns: u64,
}

const NSEC_PER_SEC: u64 = 1_000_000_000;

impl Pacer {
    /// Caps at `cap_fps` on an output refreshing at `output_hz` (both at
    /// least 1).
    pub fn new(cap_fps: u32, output_hz: u32) -> Self {
        let interval_ns = NSEC_PER_SEC / u64::from(cap_fps.max(1));
        let period_ns = NSEC_PER_SEC / u64::from(output_hz.max(1));

        let hold_ns = if interval_ns > period_ns {
            interval_ns - period_ns / 2
        } else {
            0
        };

        Self {
            hold_ns,
            next_ns: 0,
        }
    }

    /// A frame arrived at `now_ns`.
    pub fn frame(&mut self, now_ns: u64) {
        self.next_ns = now_ns.saturating_add(self.hold_ns);
    }

    /// `None`: arm now; `Some(deadline)`: arm at the deadline.
    pub fn arm_at(&self, now_ns: u64) -> Option<u64> {
        (now_ns < self.next_ns).then_some(self.next_ns)
    }
}
