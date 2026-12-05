//! Bodies of the Windows, Screens and Region tabs.
use super::{
    hit::Hit,
    images::{Image, Subject},
    layout::CARD_THUMB,
    model::{Card, Choice, Zone, ultrawide_name},
    paint::View,
    ui::{
        painter::{Painter, State},
        widgets::{BODY, Kind, SMALL},
    },
};

use stilra_ui::{Rect, Rgba, text::Style, widgets::ListView};

const CARD_TITLE: Style = Style::new(13, 600);
const BIG: Style = Style::new(15, 600);
const RADIUS: i32 = 12;

pub fn windows(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let cards = view.model.cards(view.catalog);

    if cards.is_empty() {
        empty(painter, view);
        return;
    }

    painter.clip(layout.grid.area());

    let tiles = ListView::new(layout.grid, cards.len()).position(layout.scroll, None);

    for (index, rect) in tiles.visible_cells() {
        let card = &cards[index];
        let selected = view.model.choice == Some(Choice::Window(card.toplevel.handle));
        let state = State {
            hover: view.hovered(Hit::Card(index)) && !card.toplevel.excluded(),
            focus: view.model.zone == Zone::Grid && view.model.focus == index,
            selected,
            disabled: card.toplevel.excluded(),
            ..State::default()
        };

        window_card(painter, view, rect, card, index, state);
    }

    painter.clip(Rect::new(0, 0, i32::MAX / 2, i32::MAX / 2));
    painter
        .brush()
        .scroll_shadows(layout.grid.area(), layout.scroll, layout.max_scroll);
}

fn window_card(
    painter: &mut Painter<'_>,
    view: &View<'_>,
    rect: Rect,
    card: &Card<'_>,
    index: usize,
    state: State,
) {
    let (toplevel, asking) = (card.toplevel, card.asking);
    let theme = painter.theme;
    let thumb = Rect::new(rect.x + 8, rect.y + 8, rect.width - 16, CARD_THUMB - 8);

    if state.selected {
        painter.fill(rect, RADIUS, theme.soft);
        painter.ring(rect, RADIUS, 2, theme.accent);
    } else {
        painter.fill(rect, RADIUS, theme.card);
    }

    if asking {
        painter.dashed(rect, theme.text3);
    }

    painter.fill(thumb, 8, theme.off);
    show_image(
        painter,
        view.images.get(&Subject::Window(toplevel.handle)),
        thumb,
    );

    if toplevel.excluded() {
        painter.hatch(thumb, theme.border);

        let pill = Rect::new(thumb.x + 12, thumb.center().1 - 22, thumb.width - 24, 44);

        painter.fill(
            pill,
            10,
            Rgba {
                alpha: 255,
                ..theme.popover
            },
        );
        painter.label_centered(
            "Hidden from capture",
            SMALL,
            pill.offset(0, -9),
            theme.text1,
        );

        let rule = format!("Rule: {}", toplevel.excluded_by);
        let rule = painter.text.ellipsize(&rule, SMALL, pill.width - 16);

        painter.label_centered(&rule, SMALL, pill.offset(0, 9), theme.text3);
    }

    if index < 9 && !toplevel.excluded() {
        painter.pill(
            Rect::new(thumb.x + 6, thumb.y + 6, 22, 20),
            &(index + 1).to_string(),
            state.selected,
        );
    }

    let tag = if asking {
        "App asking"
    } else {
        toplevel.state.tag()
    };
    let tag_width = painter.text.measure(tag, SMALL) + 18;

    painter.chip(
        Rect::new(thumb.right() - tag_width - 6, thumb.y + 6, tag_width, 22),
        tag,
        theme.text2,
    );

    let text_width = rect.width - 24;
    let title_area = Rect::new(
        rect.x + 12,
        thumb.bottom() + 6,
        text_width,
        2 * CARD_TITLE.line(),
    );

    painter.paragraph(&toplevel.title, CARD_TITLE, title_area, 2, theme.text1);

    let meta = format!("{} · WS {}", toplevel.app_id, toplevel.workspace);
    let meta = painter.text.ellipsize(&meta, SMALL, text_width);

    painter.label(
        &meta,
        SMALL,
        rect.x + 12,
        rect.bottom() - SMALL.line() - 4,
        theme.text3,
    );

    if state.hover {
        painter.hover(rect, RADIUS);
    }

    if state.focus {
        painter.focus_ring(rect, RADIUS);
    }
}

/// Aspect-fit blit of a thumbnail centered in `area`.
fn show_image(painter: &mut Painter<'_>, image: Option<&Image>, area: Rect) {
    let Some(image) = image else {
        return;
    };

    let scale =
        (area.width as f32 / image.width as f32).min(area.height as f32 / image.height as f32);
    let (width, height) = (
        (image.width as f32 * scale) as i32,
        (image.height as f32 * scale) as i32,
    );
    let at = area.place(width, height, 0.5, 0.5);
    let output_scale = painter.scale();

    painter.canvas.blit(
        &image.pixels,
        image.width,
        image.height,
        at.scaled(output_scale).raster(),
    );
}

fn empty(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let theme = painter.theme;
    let message = view.model.empty_message(view.catalog);
    let area = layout
        .grid
        .area()
        .place(layout.grid.area().width - 80, 70, 0.5, 0.35);

    painter.paragraph(&message, BIG, area, 3, theme.text2);

    let actions = view.model.empty_actions();
    let first = 3 - actions.len();

    for (slot, action) in actions.iter().enumerate() {
        let state = State {
            hover: view.hovered(Hit::Empty(*action)),
            ..State::default()
        };

        painter.button(
            layout.empty[first + slot],
            action.label(),
            Kind::Secondary,
            state,
        );
    }
}

pub fn screens(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let theme = painter.theme;

    for (index, (output, rect)) in view
        .catalog
        .outputs
        .iter()
        .zip(&layout.displays)
        .enumerate()
    {
        let selected = view.model.choice == Some(Choice::Output(output.name.clone()));
        let focus = view.model.zone == Zone::Grid && view.model.focus == index;

        painter.fill(*rect, 10, if selected { theme.soft } else { theme.card });
        painter.fill(rect.inset(6), 6, theme.off);
        show_image(
            painter,
            view.images.get(&Subject::Output(output.name.clone())),
            rect.inset(6),
        );

        if selected {
            painter.ring(*rect, 10, 2, theme.accent);
        }

        painter.pill(
            Rect::new(rect.x + 12, rect.y + 12, 22, 20),
            &(index + 1).to_string(),
            selected,
        );

        let mode = output.mode;
        let hertz = (mode.refresh_mhz + 500) / 1000;
        let caption = format!(
            "{} · {} × {} · {hertz} Hz{}",
            output.name,
            mode.width,
            mode.height,
            if mode.hdr { " · HDR" } else { "" }
        );
        let caption = painter.text.ellipsize(&caption, SMALL, rect.width);

        painter.label(&caption, SMALL, rect.x, rect.bottom() + 6, theme.text2);

        if view.hovered(Hit::Display(index)) {
            painter.hover(*rect, 10);
        }

        if focus {
            painter.focus_ring(*rect, 10);
        }
    }

    painter.label(
        "Or share part of a display",
        BODY,
        layout.chips_label.x,
        layout.chips_label.y,
        theme.text2,
    );

    for (slot, (output, part, rect)) in layout.chips.iter().enumerate() {
        let name = view.catalog.outputs[*output].name.clone();
        let selected = view.model.choice == Some(Choice::Ultrawide(name, *part));
        let state = State {
            hover: view.hovered(Hit::Chip(slot)),
            selected,
            ..State::default()
        };

        painter.tab(*rect, ultrawide_name(*part), state);

        if selected {
            painter.ring(*rect, 10, 2, theme.accent);
        }
    }

    if layout.chips.is_empty() {
        painter.label(
            "Ultrawide parts appear on displays wider than 16:9",
            SMALL,
            layout.chips_label.x,
            layout.chips_label.bottom() + 12,
            theme.text3,
        );
    }

    let virtual_row = Rect::new(
        layout.chips_label.x,
        layout.chips_label.bottom() + 60,
        300,
        20,
    );

    painter.label(
        "Virtual screen · Not available yet",
        SMALL,
        virtual_row.x,
        virtual_row.y,
        theme.text3,
    );
}

pub fn region(painter: &mut Painter<'_>, view: &View<'_>) {
    let layout = view.layout;
    let theme = painter.theme;
    let area = layout
        .grid
        .area()
        .place(layout.grid.area().width - 80, 60, 0.5, 0.3);

    painter.paragraph(
        "Draw a region on this display. The picker hides while you drag.",
        BIG,
        area,
        3,
        theme.text2,
    );

    let state = State {
        hover: view.hovered(Hit::RegionButton),
        focus: view.model.zone == Zone::Grid,
        ..State::default()
    };

    painter.button(layout.region_button, "Draw a region", Kind::Primary, state);
}
