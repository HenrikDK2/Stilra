//! Picker dialog geometry for one model state; paint and hit testing share it.
use super::{
    data::Catalog,
    model::{Model, Setting, Tab},
    ui::{dialog, widgets::segments},
};

use stilra_ui::{Rect, ViewportGrid, widgets::DialogCard};

use crate::grants::source::UltrawidePart;

const DIALOG_SIZE: (i32, i32) = (1120, 760);

pub struct Layout {
    pub card: DialogCard,
    pub dialog: Rect,
    pub icon: Rect,
    pub filter: Rect,
    pub tabs: [Rect; 3],
    pub grid: ViewportGrid,
    pub sources: Rect,
    pub options: Rect,
    pub thumb_height: i32,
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
        let dialog = dialog::frame(width, height, DIALOG_SIZE, 12);
        let card = DialogCard::within(dialog, dialog.height);
        let compact = dialog.height < 500;
        let pad = if compact { 12 } else { 20 };
        let icon_size = if compact { 32 } else { 44 };
        let header_height = if compact { 56 } else { 72 };
        let inner = dialog.inset(pad);
        let tabs_y = dialog.y + header_height;
        let filter_width = (inner.width / 3).clamp(72, 220);
        let tab_width = ((inner.width - filter_width - 12) / 3).clamp(1, 110);
        let tabs = [0, 1, 2]
            .map(|index| Rect::new(inner.x + index * (tab_width + 4), tabs_y, tab_width, 32));
        let stack_footer = model.context.remember && inner.width < 510;

        let footer_height = if stack_footer {
            76
        } else if compact {
            46
        } else {
            60
        };

        let footer = Rect::new(
            dialog.x,
            dialog.bottom() - footer_height,
            dialog.width,
            footer_height,
        );
        let body_top = tabs_y + 36 + pad;
        let body_height = (footer.y - body_top - pad).max(1);
        let side_width = (inner.width * 34 / 100).clamp(92, 320);
        let side = Rect::new(
            inner.right() - side_width,
            body_top,
            side_width,
            body_height,
        );
        let left = Rect::new(
            inner.x,
            body_top,
            (side.x - inner.x - pad).max(1),
            body_height,
        );
        let columns = ((left.width + 10) / 156).clamp(1, 3);
        let thumb_height = (left.width / columns * 9 / 16).clamp(44, 146);
        let grid = ViewportGrid::in_rect(left)
            .columns(columns)
            .row_height(thumb_height + 61)
            .gap(10);

        let count = model.cards(catalog).len();
        let max_scroll = grid.max_scroll(count);
        let scroll = model.scroll.clamp(0, max_scroll);
        let (displays, chips, chips_label) = screens(left, catalog);
        let setting_count = model.visible_settings().len() as i32;
        let row_limit = if compact { 24 } else { 34 };
        let row_height = (side.height / setting_count.max(1)).clamp(14, row_limit);
        let extra = (side.height - row_height * setting_count - 8).max(0);

        let preview_height = if extra >= 66 {
            (extra - 6).min(side.width * 9 / 16)
        } else {
            0
        };

        let facts_height = if extra >= preview_height + 66 { 60 } else { 0 };
        let preview = Rect::new(side.x, side.y, side.width, preview_height);
        let kv = Rect::new(side.x, preview.bottom() + 6, side.width, facts_height);

        let settings_top = if preview_height > 0 {
            kv.bottom() + 2
        } else {
            side.y
        };

        let (remember, cancel, primary) = actions(inner, footer, compact, stack_footer);
        let empty_width = ((left.width - 12) / 3).clamp(1, 146);
        let empty_row = left.place(3 * empty_width + 12, 32, 0.5, 0.72);

        Self {
            card,
            icon: Rect::new(inner.x, dialog.y + pad, icon_size, icon_size),
            filter: Rect::new(inner.right() - filter_width, tabs_y, filter_width, 32),
            dialog,
            tabs,
            grid,
            sources: left,
            options: side,
            thumb_height,
            scroll,
            max_scroll,
            displays,
            chips,
            chips_label,
            region_button: left.place(left.width.min(220), 34, 0.5, 0.76),
            empty: [0, 1, 2].map(|slot| {
                let x = empty_row.x + slot * (empty_width + 6);

                Rect::new(x, empty_row.y, empty_width, 32)
            }),
            preview,
            kv,
            settings: settings(model, side, settings_top, row_height),
            remember,
            cancel,
            primary,
            footer,
        }
    }

    pub fn remember_cells(&self) -> Vec<Rect> {
        segments(self.remember, 3)
    }
}

fn actions(inner: Rect, footer: Rect, compact: bool, stacked: bool) -> (Rect, Rect, Rect) {
    let height = if compact { 32 } else { 38 };
    let primary_width = (inner.width / 3).clamp(88, 132);
    let cancel_width = if compact { 68 } else { 82 };
    let y = footer.bottom() - (if compact { 7 } else { 11 }) - height;
    let primary = Rect::new(inner.right() - primary_width, y, primary_width, height);
    let cancel = Rect::new(primary.x - 8 - cancel_width, y, cancel_width, height);

    let remember = if stacked {
        Rect::new(inner.x, footer.y + 4, inner.width, 30)
    } else {
        let width = (cancel.x - inner.x - 8).clamp(0, 290);

        Rect::new(inner.x, y, width, height)
    };

    (remember, cancel, primary)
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
    let has_ultrawide = catalog.outputs.iter().any(|output| output.mode.ultrawide());
    let labels_height = if has_ultrawide { 68 } else { 22 };
    let space = Rect::new(
        area.x,
        area.y,
        area.width,
        (area.height - labels_height).clamp(1, 300),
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
                ((mode.width as f32 * scale) as i32 - 4).max(1),
                ((mode.height as f32 * scale) as i32 - 4).max(1),
            )
        })
        .collect();

    let label = Rect::new(area.x, space.bottom() + 20, area.width, 16);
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
            let width = (area.width / 3).max(1);
            chips.push((
                index,
                part,
                Rect::new(
                    area.x + slot as i32 * width,
                    label.bottom() + 2,
                    (width - 4).max(1),
                    26,
                ),
            ));
        }
    }

    (displays, chips, label)
}

fn settings(model: &Model, side: Rect, top: i32, row_height: i32) -> Vec<(Setting, Rect)> {
    model
        .visible_settings()
        .into_iter()
        .enumerate()
        .map(|(row, setting)| {
            (
                setting,
                Rect::new(
                    side.x,
                    top + row as i32 * row_height,
                    side.width,
                    row_height,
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
