//! The declaration of [`OverviewInputState`].

use super::*;

/// Overview input behaviour of the compositor.
pub(crate) trait OverviewInputState {
    fn overview_key(&mut self, key: u32, down: bool) -> bool;
    /// Switches to the selection once a modifier held at opening is released.
    fn overview_modifiers(&mut self, before: u32, after: u32);
    fn cycle_overview(&mut self);
    fn select_overview(&mut self, workspace: usize, now: u64);
    fn finish_overview(&mut self, cancel: bool);
    fn overview_resume_pointer(&mut self);
    fn overview_fade(&mut self, target: f32, now: u64);
    fn advance_overview(&mut self, now: u64);
    fn overview_cards(&self, monitor: usize) -> Option<Cards>;
    fn sync_overview_cards(&mut self);
    fn overview_pointer(&mut self) -> bool;
    fn overview_hit(&mut self, hit: Option<usize>);
    fn overview_button(&mut self, button: u32, down: bool) -> bool;
}
