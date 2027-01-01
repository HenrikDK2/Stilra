//! Keyboard and pointer state for the compositor's workspace overview.

use crate::state::access::AccessState as _;
use wm_core::{focus::WORKSPACES, layout::Rect};
pub(crate) mod chrome;
pub(crate) mod input;
mod scene;

pub(crate) use scene::Scene;

pub(crate) use wm_state::anim::overview::{Cards, Overview, SCRIM, Session, blur_mix};

use crate::state::State;

/// Overview behaviour of the compositor.
pub(crate) trait OverviewState {
    /// The monitor the overview is on; the others show none of it.
    fn overview_area(&self) -> Rect;
    /// Something the overview shows changed: a window under the blur or on a card.
    fn damage_overview(&mut self);
    /// The overview itself changed. `whole`: more than the feedback of its cards.
    fn refresh_overview(&mut self, whole: bool);
    fn occupied_workspaces(&self) -> impl Iterator<Item = usize> + '_;
}

impl OverviewState for State {
    fn overview_area(&self) -> Rect {
        let shown = self.render.anim.overview.output;
        let output = shown.and_then(|index| self.outputs.get(index));

        output.map_or_else(|| self.bounds(), |output| output.canvas)
    }

    #[inline]
    fn damage_overview(&mut self) {
        self.dirty.add(self.overview_area());
    }

    fn refresh_overview(&mut self, whole: bool) {
        let feedback = self.render.anim.overview.feedback_area();
        let area = feedback
            .filter(|_| !whole)
            .unwrap_or_else(|| self.overview_area());

        self.dirty.add_over(area);
    }

    #[inline]
    fn occupied_workspaces(&self) -> impl Iterator<Item = usize> + '_ {
        (0..WORKSPACES).filter(|&workspace| self.model.workspace_windows(workspace).len() != 0)
    }
}

/// Overview behaviour of the compositor.
#[cfg(feature = "unit-tests")]
pub trait OverviewTestsState {
    /// The pointer enters or leaves the first card at the time of the last step.
    fn hover_first_card(&mut self, over: bool);
}

#[cfg(feature = "unit-tests")]
impl OverviewTestsState for State {
    fn hover_first_card(&mut self, over: bool) {
        let duration = self.render.anim.overview_duration(135);
        let overview = &mut self.render.anim.overview;
        let card = overview.cards.unwrap().workspaces[0];
        overview.hover[card].target(u8::from(over).into(), overview.now, duration);
        self.refresh_overview(false);
    }
}
