use crate::{
    render::overview::{OverviewState as _, input::OverviewInputState as _},
    state::State,
};
pub(crate) use wm_state::anim::overview::chrome::Key;

/// Overview chrome behaviour of the compositor.
pub(crate) trait OverviewChromeState {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::window_management::overview::OverviewControlState;
    use crate::{commit::damage::DamageStateOps as _, render::overview::Session};
    use stilra_ui_core::Theme;
    use wm_core::{focus::WORKSPACES, layout::Rect};
    use wm_state::anim::overview::{Cards, chrome::Chrome};

    /// Only a mapped window can be on a card: an animated pointer image is on none.
    #[stilra_unit::test]
    fn commits_that_no_card_shows_do_not_repaint_the_overview() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.render.anim.overview.session = Some(Session {
            origin: 0,
            enabled: true,
            hold: 0,
        });
        let surface = &mut state.surfaces[0];
        assert!(surface.rect.is_none() && !surface.mapped);
        surface.damage.add(Rect::new(0, 0, 8, 8));
        state.dirty.clear();
        state.damage_committed_surface(0);
        assert!(state.dirty.is_empty());

        // A window of a hidden workspace is on its card.
        state.surfaces[0].mapped = true;
        state.damage_committed_surface(0);
        assert!(!state.dirty.is_empty());
    }

    /// A card sync may run while a frame is drawn, so it only asks for the pointer to be
    /// routed again; the frame loop does that after the draw.
    #[stilra_unit::test]
    fn closing_from_a_card_sync_leaves_the_pointer_for_after_the_draw() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.render.anim.overview.session = Some(Session {
            origin: 0,
            enabled: true,
            hold: 0,
        });
        // An output with no area has room for no card.
        state.outputs[0].canvas = Rect::new(0, 0, 0, 0);
        state.sync_overview_cards();
        assert!(state.render.anim.overview.session.is_none());
        assert!(state.render.anim.overview.repoint);

        state.settle_overview_pointer();
        assert!(!state.render.anim.overview.repoint);
    }

    #[stilra_unit::test]
    fn release_drops_chrome_buffers_and_keeps_generation() {
        let mut chrome = Chrome::default();
        let output = stilra_ui_core::Rect::new(0, 0, 1280, 720);
        let cards = Cards {
            grid: stilra_ui_core::widgets::WorkspaceGrid::new(output, 2, 1.0),
            workspaces: [0; WORKSPACES],
            count: 2,
        };
        let key = Key {
            cards,
            states: [[0; 3]; WORKSPACES],
            enabled: true,
            theme: [0; 7],
        };
        let theme = Theme::default();
        chrome.prepare(key, &theme);

        let (rect, bytes, first_gen) = chrome.pixels().expect("prepared chrome");
        assert!(rect.w > 0 && rect.h > 0);
        assert_eq!(bytes.len(), chrome.argb.len() * 4);
        assert_eq!(bytes, stilra_sys::memory::pixel_bytes(&chrome.argb));
        assert!(chrome.text.is_some());
        assert!(chrome.argb.capacity() > 0);

        chrome.release();
        assert!(chrome.pixels().is_none());
        assert!(chrome.key.is_none());
        assert!(chrome.text.is_none());
        assert_eq!(chrome.argb.capacity(), 0);
        assert_eq!(chrome.generation, first_gen);
    }
}
