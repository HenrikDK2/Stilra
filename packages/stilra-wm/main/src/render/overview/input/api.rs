//! The declaration of [`OverviewInputState`].

use super::*;

/// The overview's cards and fades.
pub(crate) trait OverviewInputState {
    /// Fades the scene out and the cursor back, after the session was taken.
    fn close_overview(&mut self, now: u64, enabled: bool);
    /// Lets a session opened during a grab take the pointer; `true` when it just did.
    fn resume_overview_session(&mut self) -> bool;
    fn overview_fade(&mut self, target: f32, now: u64);
    fn advance_overview(&mut self, now: u64);
    fn overview_cards(&self, monitor: usize) -> Option<Cards>;
    fn sync_overview_cards(&mut self);
    fn overview_pointer(&mut self) -> bool;
    fn overview_hit(&mut self, hit: Option<usize>);
}
