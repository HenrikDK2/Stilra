//! Source tiles, their secondary details, and the region entry point.
use super::{
    hit::Hit,
    images::Subject,
    model::{Choice, ultrawide_name},
    paint::View,
    ui::painter::{Painter, State},
};

use stilra_ui::{
    Rect,
    text::Style,
    widgets::{Button, ListView, PreviewTile, Tab, Tooltip},
};

const BODY: Style = Style::new(13, 400);

pub fn windows(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let cards = view.model.cards(view.catalog);

    if cards.is_empty() {
        empty(painter, view);
        return;
    }

    let tiles = ListView::new(layout.grid, cards.len()).position(layout.scroll, None);
    let mut brush = painter.brush();

    for (index, rect) in tiles.visible_cells() {
        let top = cards[index].toplevel;
        let subject = Subject::Window(top.handle);
        let mut tile = PreviewTile::new(rect, &top.title);

        if let Some(image) = view.images.get(&subject) {
            tile = tile.with_image((image.width, image.height), &image.pixels);
        }

        tile.paint(
            &mut brush,
            State {
                selected: view.model.choice == Some(Choice::Window(top.handle)),
                hover: view.hovered(Hit::Card(index)) && !top.excluded(),
                disabled: top.excluded(),
                ..State::default()
            },
        );

        if top.excluded() {
            let ink = brush.theme.text3;
            brush.caption("Hidden from capture", BODY, tile.preview(), ink);
        }
    }
}

fn empty(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let area = layout.grid.area();
    let message = view.model.empty_message(view.catalog);
    let ink = painter.theme.text2;
    let mut brush = painter.brush();

    brush.paragraph(
        &message,
        BODY,
        area.place(area.width, 48, 0.5, 0.16),
        2,
        ink,
    );

    let actions = view.model.empty_actions();
    let first = 3 - actions.len();

    for (slot, &action) in actions.iter().enumerate() {
        Button::toolbar_caption(layout.empty[first + slot], action.label()).paint(
            &mut brush,
            State {
                hover: view.hovered(Hit::Empty(action)),
                ..State::default()
            },
        );
    }
}

pub fn screens(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let outputs = &view.catalog.outputs;
    let tiles = ListView::new(layout.grid, outputs.len()).position(layout.scroll, None);
    let mut brush = painter.brush();

    for (index, rect) in tiles.visible_cells() {
        let output = &outputs[index];
        let subject = Subject::Output(output.name.clone());
        let mut tile = PreviewTile::new(rect, &output.name);

        if let Some(image) = view.images.get(&subject) {
            tile = tile.with_image((image.width, image.height), &image.pixels);
        }

        let selected =
            matches!(&view.model.choice, Some(Choice::Output(name)) if name == &output.name);
        tile.paint(
            &mut brush,
            State {
                selected,
                hover: view.hovered(Hit::Card(index)),
                ..State::default()
            },
        );
    }

    if let Some(output) = outputs.iter().find(|output| output.mode.ultrawide()) {
        let ink = brush.theme.text2;
        brush.label_left("Share part of a display", BODY, layout.chips_label, ink);

        for (index, part) in super::pointer::PARTS.into_iter().enumerate() {
            let selected = matches!(&view.model.choice, Some(Choice::Ultrawide(name, picked))
                if name == &output.name && *picked == part);
            Tab::new(layout.chips[index], ultrawide_name(part))
                .style(BODY)
                .paint(
                    &mut brush,
                    State {
                        selected,
                        hover: view.hovered(Hit::Chip(index)),
                        ..State::default()
                    },
                );
        }
    }
}

pub fn region(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let area = layout.grid.area();
    let ink = painter.theme.text2;
    let mut brush = painter.brush();
    brush.paragraph(
        "Drag across the part of the display you want to share.",
        BODY,
        area.place(area.width, 40, 0.5, 0.15),
        2,
        ink,
    );
    Button::toolbar_caption(layout.region_button, "Draw a region").paint(
        &mut brush,
        State {
            hover: view.hovered(Hit::RegionButton),
            ..State::default()
        },
    );
}

pub fn metadata(painter: &mut Painter<'_>, view: &View<'_>) {
    let Some(Hit::Card(index)) = view.hover else {
        return;
    };

    let layout = view.layout;

    if !layout
        .grid
        .visible(view.model.item_count(view.catalog), layout.scroll)
        .contains(&index)
    {
        return;
    }

    let mut brush = painter.brush();

    let (title, detail) = match view.model.tab {
        super::model::Tab::Windows => {
            let cards = view.model.cards(view.catalog);
            let Some(card) = cards.get(index) else { return };
            let top = card.toplevel;

            let info = if top.excluded() {
                format!("Hidden by {}", top.excluded_by)
            } else {
                let dimensions = if top.width > 0 && top.height > 0 {
                    format!("{} × {} · ", top.width, top.height)
                } else {
                    String::new()
                };

                let status = if card.asking {
                    "App asking"
                } else {
                    top.state.tag()
                };
                format!("{dimensions}SDR · WS {} · {status}", top.workspace)
            };
            (top.title.as_str(), info)
        }
        super::model::Tab::Screens => {
            let Some(output) = view.catalog.outputs.get(index) else {
                return;
            };

            let mode = output.mode;
            let kind = if mode.hdr { "HDR" } else { "SDR" };
            (
                output.name.as_str(),
                format!("{} × {} · {kind}", mode.width, mode.height),
            )
        }
        super::model::Tab::Region => return,
    };

    let cell = layout.grid.cell(index, layout.scroll);
    let tooltip = Tooltip::new(title).detail(&detail).style(BODY);
    let (width, height) = tooltip.size();
    let x = cell
        .x
        .min(layout.dialog.right() - width - 8)
        .max(layout.dialog.x);
    let y = (cell.y - height - 4).max(layout.title.bottom());
    tooltip.paint(&mut brush, Rect::new(x, y, width, height));
}
