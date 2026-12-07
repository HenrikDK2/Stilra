use super::{Overview, Rect, WorkspaceGrid};
use crate::state::State;
use stilra_ui::{Painter, Shapes, Text, Theme};
use wm_core::focus::WORKSPACES;

#[derive(Default)]
pub(super) struct Chrome {
    key: Option<Key>,
    text: Option<Text>,
    shapes: Shapes,
    argb: Vec<u32>,
    bytes: Vec<u8>,
    generation: u64,
}

#[derive(PartialEq)]
struct Key {
    grid: WorkspaceGrid,
    states: [[u8; 3]; WORKSPACES],
    enabled: bool,
    theme: [u32; 7],
}

impl Chrome {
    fn prepare(&mut self, key: Key, theme: &Theme) {
        if self.key.as_ref() == Some(&key) {
            return;
        }

        let area = key.grid.bounds();
        self.argb.resize((area.width * area.height) as usize, 0);
        self.argb.fill(0);
        let text = self
            .text
            .get_or_insert_with(|| Text::new("Inter", "Noto Sans Mono"));
        let mut painter = Painter::in_region(&mut self.argb, area, 1, &mut self.shapes);
        let mut brush = painter.widgets(text, theme);
        key.grid.paint(
            &mut brush,
            |id| key.states[id].map(|value| f32::from(value) / 255.0),
            key.enabled,
        );

        self.bytes.clear();
        self.bytes
            .extend(self.argb.iter().flat_map(|pixel| pixel.to_le_bytes()));
        self.generation = self.generation.wrapping_add(1);
        self.key = Some(key);
    }

    pub(super) fn pixels(&self) -> Option<(Rect, &[u8], u64)> {
        let area = self.key.as_ref()?.grid.bounds();
        Some((
            Rect::new(area.x, area.y, area.width, area.height),
            &self.bytes,
            self.generation,
        ))
    }
}

impl State {
    pub(crate) fn prepare_overview(&mut self) {
        if !self.anim.overview.visible() || self.session_lock.locked() {
            return;
        }

        if !self.dirty.is_empty() {
            self.dirty.add(self.bounds());
        }

        let monitor = self.model.focused_monitor();
        let Some(output) = self.outputs.get(monitor) else {
            return;
        };

        let theme = &self.theme;
        let overview = &mut self.anim.overview;
        let grid = Overview::grid(output.canvas, output.scale.factor());
        overview.output = Some(monitor);
        overview.grid = Some(grid);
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
                grid,
                states,
                enabled: overview.enabled,
                theme: colors.map(stilra_ui::Rgba::to_u32),
            },
            theme,
        );
    }
}
