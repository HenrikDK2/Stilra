mod name;
use stilra_ui::{
    Brush, IconKind, Rect, Rgba,
    text::Style,
    widgets::{Badge, Button, Tooltip, column_dividers},
};

use super::{BODY, SMALL, alpha, inset, state, symbol, write_memory, write_percent, write_rate};
use crate::{App, Hit, LEVELS, Layout, Process, level, table::Kind};
use std::fmt::Write;

const RSS_NOTE: &str = "Summed RSS · Shared pages may count more than once";

const HEADINGS: [&str; 8] = [
    "Name", "PID", "Status", "CPU", "Memory", "Disk", "Network", "Priority",
];

/// Return the bubble bounds so the next hover can erase it.
pub(super) fn paint(brush: &mut Brush, app: &mut App, layout: &Layout) -> Rect {
    headers(brush, app, layout);
    let clip = brush.painter.clip();
    brush.painter.set_clip(layout.list.intersection(clip));
    if app.visible.is_empty() {
        empty(brush, app, layout);
    }
    let tree = app.filter == 1 && app.query.value().trim().is_empty();
    let mut tip = None;
    // Its tooltip also covers strips of the window without the row.
    let tipped = if app.hover == Hit::None {
        app.focus
    } else {
        app.hover
    };
    for index in app.scroll.visible() {
        let row = layout.row(index);
        let hidden = !row.intersects(brush.painter.clip());
        if hidden && (tipped != Hit::Row(index) || !row.intersects(layout.list)) {
            continue;
        }
        let kind = &app.visible[index].kind;
        if matches!(kind, Kind::Member(_)) {
            brush.tint(row, 0, alpha(brush.theme.card, 4), 1.);
        }
        highlight(brush, app, row, index);
        let process = &app.snapshot.processes[app.visible[index].index];
        let cells = layout.columns.map(|area| Rect {
            y: row.y,
            height: row.height,
            ..area
        });
        let disclosure = if matches!(kind, Kind::Group(_)) {
            app.motion
                .disclosure(process.key, app.expanded.contains(&process.key))
        } else {
            0.
        };
        let (label, style, title) = name::paint(
            brush,
            &mut app.icons,
            process,
            kind,
            cells[0],
            tree.then_some(disclosure),
        );
        let hit = Hit::Row(index);
        let hover = app.hover == hit;
        if hover
            && matches!(kind, Kind::Group(_))
            && app.pointer.is_some_and(|(x, y)| cells[4].contains(x, y))
        {
            tip = Some((Tooltip::new(RSS_NOTE), cells[4], false));
        } else if tree && (hover || (app.hover == Hit::None && app.focus == hit)) {
            tip = Some((Tooltip::new(title).style(style), label, true));
        }
        values(brush, app.row(index), kind, cells, row.width);
        if let Kind::Member(branch) = kind {
            let amount = app.motion.disclosure(branch.root, true);
            brush.tint(row, 0, brush.theme.popover, 1. - amount);
        }
    }
    brush.painter.set_clip(clip);
    let list = layout.list;
    let track = Rect::new(list.right() - 8, list.y + 4, 4, list.height - 8);
    super::scroll_thumb(brush, app, track, layout.scroll_px, app.scroll.max());
    if app.menu.is_none() && app.dialog.is_none() {
        let bounds = layout.bounds.inset(8);
        if let Some((tooltip, area, overflow)) = tip {
            if overflow {
                return tooltip.paint_overflow_name(brush, area, bounds);
            }
            return tooltip.paint_above(brush, area, bounds);
        }
        if app.filter == 1 && app.focus == Hit::Column(4) {
            return Tooltip::new(RSS_NOTE).paint_above(brush, layout.columns[4], bounds);
        }
    }
    Rect::default()
}

fn headers(brush: &mut Brush, app: &App, layout: &Layout) {
    let area = layout.header;
    let theme = brush.theme;
    brush.frame(area, 0, theme.empty, None);
    brush.separator(Rect { height: 1, ..area });
    brush.separator(Rect {
        y: area.bottom() - 1,
        height: 1,
        ..area
    });
    let headings = layout.headings();
    let mut dividers = layout.dividers();
    for (index, column) in layout.columns.into_iter().enumerate() {
        if column.is_empty() {
            continue;
        }
        let status = state(app, Hit::Column(index));
        let heading = headings[index];
        // Replace the two divider strokes with the ring. Include the
        // right-hand pixel because rectangles have an exclusive end.
        let mut button_area = heading.inset(2);
        if status.focus {
            button_area.x = heading.x;
            button_area.width = heading.width + 1;
            for x in &mut dividers {
                if *x == Some(heading.x) || *x == Some(heading.right()) {
                    *x = None;
                }
            }
        }
        let button = Button::flat_tile(button_area).radius(4);
        button
            .pointer_tint(super::tint(app, Hit::Column(index)))
            .paint(brush, status);
        let sorted = app.sort == index;
        let ink = if sorted {
            theme.accent_text
        } else if status.hover {
            theme.text1
        } else {
            theme.text2
        };
        let title = HEADINGS[index];
        if sorted {
            let width = brush.text.measure(title, SMALL);
            let x = column.x + width + 4;
            let arrow = if app.descending {
                IconKind::ChevronDown
            } else {
                IconKind::ChevronUp
            };
            symbol(
                brush,
                arrow,
                Rect::new(x, column.y, 14, column.height),
                14,
                ink,
            );
        }
        brush.label_left(title, SMALL, column, ink);
    }
    let active = match (app.pressed, app.hover) {
        (Hit::Divider(i), _) | (_, Hit::Divider(i)) => Some(i),
        _ => None,
    };
    column_dividers(brush, area, dividers, active);
}

fn empty(brush: &mut Brush, app: &App, layout: &Layout) {
    let theme = brush.theme;
    let message = if let Some(error) = &app.error {
        error
    } else if app.loading {
        "Loading processes…"
    } else if !app.query.is_empty() {
        "No matching processes"
    } else {
        "No processes to show"
    };
    let reset = app.enabled(Hit::Reset);
    let area = layout.list.inset(16).offset(0, if reset { -18 } else { 0 });
    brush.label_ellipsized(message, Style::new(14, 400), area, theme.text2);
    if reset {
        let label = if app.error.is_some() {
            "Retry"
        } else {
            "Clear filters"
        };
        Button::new(layout.reset, label)
            .ink_color(theme.accent_text)
            .paint(brush, state(app, Hit::Reset));
    }
}

fn highlight(brush: &mut Brush, app: &App, row: Rect, index: usize) {
    let status = state(app, Hit::Row(index));
    let theme = brush.theme;
    let selection = if app.visible[index].group() {
        0.
    } else {
        app.motion.row(app.row(index).key, app.selected(index))
    };
    brush.tint(row, 0, alpha(theme.soft, 28), selection);
    brush.tint(Rect { width: 3, ..row }, 0, theme.accent, selection);
    let amount = super::tint(app, Hit::Row(index));
    let press = ((amount - 0.65) / 0.35).max(0.);
    brush.tint(
        row,
        0,
        theme.card.lerp(theme.hover, press),
        (amount / 0.65).min(1.),
    );
    if status.focus && app.menu.is_none() && app.dialog.is_none() {
        brush.item_focus(row.inset(1), app.layout.list);
    }
    let rule = Rect {
        y: row.bottom() - 1,
        height: 1,
        ..row
    };
    brush.frame(rule, 0, alpha(theme.separator, 11), None);
}

fn status(brush: &mut Brush, process: &Process, cell: Rect, style: Style) {
    let theme = brush.theme;
    let dot = cell.place(7, 7, 0., 0.5);
    match process.status {
        "Running" => Badge::dot(brush.painter, dot, theme.positive()),
        "Suspended" | "Tracing stop" => brush.frame(dot, 2, theme.accent_text, None),
        "Zombie" | "Dead" => Badge::dot(brush.painter, dot, theme.danger),
        _ => brush.frame(dot, 4, Rgba::TRANSPARENT, Some(theme.text2)),
    }
    brush.label_left(process.status, style, inset(cell, 15, 8), theme.text2);
}

fn values(brush: &mut Brush, process: &Process, kind: &Kind, cells: [Rect; 8], width: i32) {
    let theme = brush.theme;
    let style = if width >= 960 { BODY } else { SMALL };
    // One buffer serves every formatted cell of the row.
    let mut text = String::new();
    if !cells[1].is_empty() {
        if matches!(kind, Kind::Group(_)) {
            text.push_str(super::UNAVAILABLE);
        } else {
            _ = write!(text, "{}", process.key.pid);
        }
        brush.label_left(&text, style, cells[1], theme.text2);
    }
    status(brush, process, cells[2], style);
    let cpu = cells[3];
    text.clear();
    write_percent(&mut text, process.cpu);
    brush.label_left(&text, style, cpu, theme.text1);
    text.clear();
    write_memory(&mut text, process.memory);
    brush.label_left(&text, style, cells[4], theme.text1);
    for (cell, value) in [(cells[5], process.disk), (cells[6], process.network)] {
        if !cell.is_empty() {
            let ink = if value.unwrap_or_default() > 0. {
                theme.text1
            } else {
                theme.text3
            };
            text.clear();
            write_rate(&mut text, value);
            brush.label_left(&text, style, cell, ink);
        }
    }
    if !cells[7].is_empty() {
        if matches!(kind,Kind::Group(s) if s.mixed_priority) {
            brush.label_left("Mixed", style, cells[7], theme.text2);
            return;
        }
        let priority = level(process.nice);
        let ink = if priority > 2 {
            theme.accent_text
        } else {
            theme.text2
        };
        brush.label_left(LEVELS[priority], style, cells[7], ink);
    }
}

#[cfg(test)]
mod tests;
