use crate::overview::input::OverviewInputState as _;
use wm_state::State;
pub use wm_state::anim::overview::chrome::Key;
use wm_window::overview::OverviewState as _;

/// Overview chrome behaviour of the compositor.
pub trait OverviewChromeState {
    /// Whether this frame has an overview.
    fn draws_overview(&self) -> bool;
    /// Before the damage of a frame is final: the cards follow the workspaces, and without
    /// the picture of an earlier frame to draw on (`kept`) the whole monitor is painted.
    fn place_overview(&mut self, kept: bool);
    fn prepare_overview(&mut self);
}

impl OverviewChromeState for State {
    #[inline]
    fn draws_overview(&self) -> bool {
        self.render.anim.overview.visible() && !self.session.lock.locked()
    }

    fn place_overview(&mut self, kept: bool) {
        if !self.draws_overview() {
            return;
        }

        if !kept && !self.dirty.is_empty() {
            self.damage_overview();
        }

        self.sync_overview_cards();
    }

    fn prepare_overview(&mut self) {
        if !self.draws_overview() {
            self.render.anim.overview.chrome.release();
            return;
        }

        let theme = &self.style.theme;
        let overview = &mut self.render.anim.overview;
        let Some(cards) = overview.cards else {
            return;
        };

        let states = std::array::from_fn(|id| {
            [
                overview.selection[id],
                overview.hover[id],
                overview.press[id],
            ]
            .map(|fade| (fade.value(overview.now) * 255.0).round() as u8)
        });
        let colors = [
            theme.popover,
            theme.hover,
            theme.track,
            theme.border,
            theme.text2,
            theme.focus,
            theme.text1,
        ];

        overview.chrome.prepare(
            Key {
                cards,
                states,
                enabled: overview.enabled,
                theme: colors.map(stilra_ui_core::Rgba::to_u32),
            },
            theme,
        );
    }
}

#[cfg(test)]
mod tests;
