//! Picker geometry shared by painting and input.
use super::{
    data::Catalog,
    model::{Model, Tab},
};

use stilra_ui::{
    Rect, ViewportGrid,
    widgets::{DialogCard, Modal, PreviewTile, SettingsPopover},
};

pub struct Layout {
    pub card: DialogCard,
    pub dialog: Rect,
    pub title: Rect,
    pub filter: Option<Rect>,
    pub tabs: [Option<Rect>; 3],
    pub grid: ViewportGrid,
    pub scroll: i32,
    pub max_scroll: i32,
    pub scrollbar: Rect,
    pub chips: [Rect; 3],
    pub chips_label: Rect,
    pub region_button: Rect,
    pub empty: [Rect; 3],
    pub options: Rect,
    pub popup: SettingsPopover,
    pub dropdown_bounds: Rect,
    pub cancel: Rect,
    pub primary: Rect,
}

impl Layout {
    pub fn new(width: i32, height: i32, model: &Model, catalog: &Catalog) -> Self {
        let bounds = Rect::new(0, 0, width, height);

        let split = model.tab == Tab::Screens && catalog.outputs.iter().any(|o| o.mode.ultrawide());
        let Dimensions {
            dialog_width,
            grid_width,
            grid_height,
            row_height,
            inset,
            gap,
            header,
            footer,
            columns,
            compact,
            chips_height,
        } = dimensions(width, height, model.source_count(catalog), split);
        let dialog_height = header + grid_height + chips_height + footer;
        let card = DialogCard::centered(bounds, dialog_width, dialog_height);
        let dialog = card.bounds();
        let inner = dialog.inset(inset);
        let title = Rect::new(inner.x, inner.y, inner.width, 32);
        let tabs_y = dialog.y + header - 32 - gap;
        let filter_on = model.tab == Tab::Windows && model.has_filter(catalog);

        let filter_width = if filter_on {
            (inner.width / 3).min(248)
        } else {
            0
        };
        let filter =
            filter_on.then(|| Rect::new(inner.right() - filter_width, tabs_y, filter_width, 32));
        let tabs = modes(model, inner.x, tabs_y, inner.width - filter_width, compact);
        let area = Rect::new(
            dialog.x + (dialog.width - grid_width) / 2,
            dialog.y + header,
            grid_width,
            grid_height,
        );
        let grid = ViewportGrid::in_rect(area)
            .columns(columns)
            .row_height(row_height)
            .gap(gap);
        let count = model.item_count(catalog);
        let max_scroll = grid.max_scroll(count);
        let scroll = model.scroll.clamp(0, max_scroll);
        let scrollbar = Rect::new(area.right() + 8, area.y, 6, area.height);
        let action_y = inner.bottom() - 32;
        let [cancel_width, primary_width] = Modal::BUTTONS;
        let primary = Rect::new(inner.right() - primary_width, action_y, primary_width, 32);
        let cancel = Rect::new(
            primary.x - Modal::BUTTON_GAP - cancel_width,
            action_y,
            cancel_width,
            32,
        );
        let options = Rect::new(area.x, action_y, 96, 32);
        let popup = SettingsPopover::leading(
            options,
            bounds.inset(8),
            model.visible_settings().len() as i32,
            304,
        )
        .label_inset(PreviewTile::INSET);
        let chips_label = Rect::new(inner.x, area.bottom() + 4, inner.width, 20);
        let chip_width = ((inner.width - 16) / 3).clamp(1, 112);
        let chips = [0, 1, 2].map(|i| {
            Rect::new(
                inner.x + i * (chip_width + 8),
                chips_label.bottom(),
                chip_width,
                28,
            )
        });
        let empty_width = ((area.width - 16) / 3).clamp(1, 146);
        let empty_row = area.place(3 * empty_width + 16, 32, 0.5, 0.72);

        Self {
            card,
            dialog,
            title,
            filter,
            tabs,
            grid,
            scroll,
            max_scroll,
            scrollbar,
            chips,
            chips_label,
            options,
            popup,
            dropdown_bounds: bounds.inset(8),
            region_button: area.place(area.width.min(160), 32, 0.5, 0.68),
            empty: [0, 1, 2].map(|slot| {
                empty_row
                    .offset(slot * (empty_width + 8), 0)
                    .place(empty_width, 32, 0.0, 0.0)
            }),
            cancel,
            primary,
        }
    }

    pub fn paint_bounds(&self, model: &Model) -> Rect {
        if !model.options_open {
            return self.dialog;
        }

        let bounds = self.dialog.union(self.popup.area());

        super::paint_side::active_menu(model, self)
            .and_then(|(_, menu)| menu.menu_area())
            .map_or(bounds, |area| bounds.union(area))
    }
}

fn modes(model: &Model, x: i32, y: i32, width: i32, compact: bool) -> [Option<Rect>; 3] {
    let count = Tab::ALL
        .iter()
        .filter(|&&tab| model.context.allows(tab))
        .count() as i32;
    let gap = if compact { 4 } else { 8 };
    let width = ((width - gap * count) / count.max(1)).clamp(1, 76);
    let mut next = x;

    Tab::ALL.map(|tab| {
        (count > 1 && model.context.allows(tab)).then(|| {
            let slot = Rect::new(next, y, width, 32);
            next += width + gap;
            slot
        })
    })
}

struct Dimensions {
    dialog_width: i32,
    grid_width: i32,
    grid_height: i32,
    row_height: i32,
    inset: i32,
    gap: i32,
    header: i32,
    footer: i32,
    columns: i32,
    compact: bool,
    chips_height: i32,
}

fn dimensions(width: i32, height: i32, total: usize, split: bool) -> Dimensions {
    let (preferred, columns) = if width >= 1920 {
        ((width * 68 / 100).min(1344), 4)
    } else if width > 1330 {
        ((width * 64 / 100).min(1024), 3)
    } else if width >= 560 {
        ((width * 64 / 100).clamp(480, 1024), 2)
    } else {
        (width - 16, 1)
    };
    let preferred = preferred.min(width - 24).max(1);
    let compact = height < 460 || width < 560;
    let inset = if compact { 12 } else { 24 };
    let gap = if compact { 8 } else { 16 };
    let header = if compact { 100 } else { 128 };
    let footer = if compact { 56 } else { 80 };
    let rows = (total.div_ceil(columns as usize) as i32).clamp(1, 3);
    let three = rows == 3;
    let limit = height * if three { 92 } else { 80 } / 100;
    let chips_height = if split { 56 } else { 0 };
    let spacing = gap * (columns - 1);
    let side_space = if three || compact { 0 } else { 32 };
    let width_limit = (preferred - 2 * inset - spacing - side_space) / columns;
    let row_limit = (limit - header - footer - chips_height - gap * (rows - 1)) / rows;
    let tile_insets = 2 * PreviewTile::INSET;
    let height_limit = (row_limit - PreviewTile::CHROME_HEIGHT) * 8 / 5 + tile_insets;
    let available = width_limit.min(height_limit).min(312);

    let tile = if available >= 24 {
        available / 8 * 8
    } else {
        24
    };
    let row_height = (tile - tile_insets) * 5 / 8 + PreviewTile::CHROME_HEIGHT;
    let grid_width = tile * columns + spacing;
    let grid_height = rows * row_height + gap * (rows - 1);

    let dialog_width = if three {
        grid_width + 2 * inset
    } else {
        preferred
    };

    Dimensions {
        dialog_width,
        grid_width,
        grid_height,
        row_height,
        inset,
        gap,
        header,
        footer,
        columns,
        compact,
        chips_height,
    }
}

impl Tab {
    pub fn from_index(index: usize) -> Self {
        Self::ALL[index.min(2)]
    }
}
