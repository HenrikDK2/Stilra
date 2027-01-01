//! The cached card pixels of the overview.

use super::Cards;
use stilra_ui_core::{Painter, Shapes, Text, Theme};
use wm_core_api::layout::Rect;
use wm_desktop_model::focus::WORKSPACES;

#[derive(Default)]
pub struct Chrome {
    pub key: Option<Key>,
    pub text: Option<Text>,
    pub shapes: Shapes,
    pub argb: Vec<u32>,
    pub generation: u64,
}

#[derive(PartialEq)]
pub struct Key {
    pub cards: Cards,
    pub states: [[u8; 3]; WORKSPACES],
    pub enabled: bool,
    pub theme: [u32; 7],
}

impl Chrome {
    pub fn prepare(&mut self, key: Key, theme: &Theme) {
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

    pub fn release(&mut self) {
        if self.key.is_none() && self.text.is_none() && self.argb.capacity() == 0 {
            return;
        }

        self.key = None;
        self.text = None;
        self.shapes = Shapes::default();
        self.argb = Vec::new();
    }

    pub fn pixels(&self) -> Option<(Rect, &[u8], u64)> {
        let area = self.key.as_ref()?.cards.grid.bounds();
        Some((
            Rect::new(area.x, area.y, area.width, area.height),
            stilra_sys::memory::pixel_bytes(&self.argb),
            self.generation,
        ))
    }
}
