use super::Cards;
use super::Rect;
use crate::render::overview::OverviewState as _;
use crate::render::overview::input::OverviewInputState as _;
use crate::state::State;
use stilra_ui_core::Painter;
use stilra_ui_core::Shapes;
use stilra_ui_core::Text;
use stilra_ui_core::Theme;
use wm_core::focus::WORKSPACES;

#[derive(Default)]
pub(super) struct Chrome {
    key: Option<Key>,
    text: Option<Text>,
    shapes: Shapes,
    argb: Vec<u32>,
    generation: u64,
}

#[derive(PartialEq)]
struct Key {
    cards: Cards,
    states: [[u8; 3]; WORKSPACES],
    enabled: bool,
    theme: [u32; 7],
}

impl Chrome {
    fn prepare(&mut self, key: Key, theme: &Theme) {
        if self.key.as_ref() == Some(&key) {
            return;
        }

        let area = key.cards.grid.bounds();
        self.argb.resize((area.width * area.height) as usize, 0);
        self.argb.fill(0);
        let text = self
            .text
            .get_or_insert_with(|| Text::new("Inter", "Noto Sans Mono"));
        let mut painter = Painter::in_region(&mut self.argb, area, 1, &mut self.shapes);
        let mut brush = painter.widgets(text, theme);
        key.cards.grid.paint(
            &mut brush,
            |slot| {
                let id = key.cards.workspaces[slot];
                (id, key.states[id].map(|value| f32::from(value) / 255.0))
            },
            key.enabled,
        );

        self.generation = self.generation.wrapping_add(1);
        self.key = Some(key);
    }

    pub(super) fn release(&mut self) {
        if self.key.is_none() && self.text.is_none() && self.argb.capacity() == 0 {
            return;
        }

        self.key = None;
        self.text = None;
        self.shapes = Shapes::default();
        self.argb = Vec::new();
    }

    pub(super) fn pixels(&self) -> Option<(Rect, &[u8], u64)> {
        let area = self.key.as_ref()?.cards.grid.bounds();
        Some((
            Rect::new(area.x, area.y, area.width, area.height),
            stilra_sys::memory::pixel_bytes(&self.argb),
            self.generation,
        ))
    }
}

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
    use crate::commit::damage::DamageStateOps as _;
    use crate::render::overview::Session;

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
