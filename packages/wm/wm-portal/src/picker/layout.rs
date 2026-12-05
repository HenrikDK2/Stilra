//! Picker dialog geometry for one model state; paint and hit testing share it.
use super::{
    data::Catalog,
    model::{Model, Setting, Tab},
    ui::{dialog, grid::Grid, widgets::segments},
};

use stilra_ui::Rect;

use crate::grants::source::UltrawidePart;

pub const DIALOG_SIZE: (i32, i32) = (1120, 900);
const MARGIN: i32 = 24;
const HEADER: i32 = 84;
const TABS: i32 = 44;
const FOOTER: i32 = 68;
const SIDE: i32 = 320;
const PAD: i32 = 20;
pub const CARD_THUMB: i32 = 150;
pub const CARD_HEIGHT: i32 = CARD_THUMB + 66;
pub const ROW_HEIGHT: i32 = 34;

pub struct Layout {
    pub dialog: Rect,
    pub icon: Rect,
    pub filter: Rect,
    pub tabs: [Rect; 3],
    pub grid: Grid,
    pub scroll: i32,
    pub max_scroll: i32,
    /// Display tiles in catalog order (Screens tab).
    pub displays: Vec<Rect>,
    /// Ultrawide chips: output index, part, rectangle.
    pub chips: Vec<(usize, UltrawidePart, Rect)>,
    pub chips_label: Rect,
    /// Region tab call to action.
    pub region_button: Rect,
    /// Empty-state buttons, left to right.
    pub empty: [Rect; 3],
    pub preview: Rect,
    pub kv: Rect,
    pub settings: Vec<(Setting, Rect)>,
    pub footer: Rect,
    pub remember: Rect,
    pub cancel: Rect,
    pub primary: Rect,
}

impl Layout {
    pub fn new(width: i32, height: i32, model: &Model, catalog: &Catalog) -> Self {
        let dialog = dialog::frame(width, height, DIALOG_SIZE, MARGIN);
        let header = Rect::new(dialog.x, dialog.y, dialog.width, HEADER);
        let footer = Rect::new(dialog.x, dialog.bottom() - FOOTER, dialog.width, FOOTER);
        let body_top = header.bottom() + TABS;
        let body = Rect::new(dialog.x, body_top, dialog.width, footer.y - body_top);
        let side = Rect::new(
            dialog.right() - SIDE - PAD,
            body.y + PAD,
            SIDE,
            body.height - 2 * PAD,
        );
        let left = Rect::new(
            dialog.x + PAD,
            body.y + PAD,
            side.x - dialog.x - 2 * PAD,
            body.height - 2 * PAD,
        );

        let tabs = tabs(dialog.x + PAD, header.bottom());
        let grid = Grid {
            area: left,
            columns: 3,
            cell_height: CARD_HEIGHT,
            gap: 14,
        };

        let count = model.cards(catalog).len();
        let max_scroll = grid.max_scroll(count);
        let scroll = model.scroll.clamp(0, max_scroll);
        let (displays, chips, chips_label) = screens(left, catalog);

        Self {
            icon: Rect::new(dialog.x + 24, dialog.y + 20, 44, 44),
            filter: Rect::new(dialog.right() - PAD - 240, dialog.y + 26, 240, 32),
            dialog,
            tabs,
            grid,
            scroll,
            max_scroll,
            displays,
            chips,
            chips_label,
            region_button: left.place(220, 44, 0.5, 0.5),
            empty: [0, 1, 2].map(|slot| left.place(150, 36, 0.5, 0.5).offset((slot - 1) * 160, 60)),
            preview: Rect::new(side.x, side.y, SIDE, SIDE * 9 / 16),
            kv: Rect::new(side.x, side.y + SIDE * 9 / 16 + 16, SIDE, 3 * 20),
            settings: settings(model, side),
            remember: Rect::new(dialog.x + PAD, footer.y + 18, 300, 32),
            cancel: Rect::new(dialog.right() - PAD - 96 - 12 - 170, footer.y + 14, 96, 40),
            primary: Rect::new(dialog.right() - PAD - 170, footer.y + 14, 170, 40),
            footer,
        }
    }

    pub fn card(&self, index: usize) -> Rect {
        self.grid.cell(index, self.scroll)
    }

    pub fn remember_cells(&self) -> Vec<Rect> {
        segments(self.remember, 3)
    }
}

fn tabs(x: i32, y: i32) -> [Rect; 3] {
    [0, 1, 2].map(|index| Rect::new(x + index * 118, y + 4, 110, 36))
}

/// Display tiles drawn to scale and the ultrawide chip row below them.
fn screens(area: Rect, catalog: &Catalog) -> (Vec<Rect>, Vec<(usize, UltrawidePart, Rect)>, Rect) {
    let modes = catalog.outputs.iter().map(|output| output.mode);
    let left = modes.clone().map(|mode| mode.x).min().unwrap_or(0);
    let top = modes.clone().map(|mode| mode.y).min().unwrap_or(0);
    let right = modes
        .clone()
        .map(|mode| mode.x + mode.width as i32)
        .max()
        .unwrap_or(1);
    let bottom = modes
        .clone()
        .map(|mode| mode.y + mode.height as i32)
        .max()
        .unwrap_or(1);
    let space = Rect::new(
        area.x,
        area.y,
        area.width,
        (area.height - 150).clamp(120, 300),
    );
    let scale = (space.width as f32 / (right - left).max(1) as f32)
        .min(space.height as f32 / (bottom - top).max(1) as f32)
        .min(0.5);
    let origin = space.place(
        ((right - left) as f32 * scale) as i32,
        ((bottom - top) as f32 * scale) as i32,
        0.5,
        0.0,
    );

    let displays = modes
        .map(|mode| {
            Rect::new(
                origin.x + ((mode.x - left) as f32 * scale) as i32,
                origin.y + ((mode.y - top) as f32 * scale) as i32,
                (mode.width as f32 * scale) as i32 - 6,
                (mode.height as f32 * scale) as i32 - 6,
            )
        })
        .collect();

    let label = Rect::new(area.x, space.bottom() + 56, area.width, 20);
    let mut chips = Vec::new();

    if let Some(index) = catalog.outputs.iter().position(|o| o.mode.ultrawide()) {
        for (slot, part) in [
            UltrawidePart::Center,
            UltrawidePart::Left,
            UltrawidePart::Right,
        ]
        .into_iter()
        .enumerate()
        {
            chips.push((
                index,
                part,
                Rect::new(area.x + slot as i32 * 130, label.bottom() + 8, 122, 34),
            ));
        }
    }

    (displays, chips, label)
}

fn settings(model: &Model, side: Rect) -> Vec<(Setting, Rect)> {
    let top = side.y + side.width * 9 / 16 + 16 + 3 * 20 + 16;

    model
        .visible_settings()
        .into_iter()
        .enumerate()
        .map(|(row, setting)| {
            (
                setting,
                Rect::new(
                    side.x,
                    top + row as i32 * ROW_HEIGHT,
                    side.width,
                    ROW_HEIGHT,
                ),
            )
        })
        .collect()
}

impl Tab {
    pub fn from_index(index: usize) -> Self {
        Self::ALL[index.min(2)]
    }
}
