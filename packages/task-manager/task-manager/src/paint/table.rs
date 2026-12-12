use stilra_ui::{
    Brush, IconKind, Rect, Rgba,
    icon::Icons,
    text::Style,
    widgets::{Badge, Button, column_dividers},
};

use super::{BODY, SMALL, alpha, green, inset, memory, percent, rate, state, symbol};
use crate::{App, Hit, LEVELS, Layout, Process, Scope, level};

const HEADINGS: [&str; 8] = [
    "Name", "PID", "Status", "CPU", "Memory", "Disk", "Network", "Priority",
];

pub(super) fn paint(brush: &mut Brush, app: &mut App, layout: &Layout) {
    headers(brush, app, layout);
    let clip = brush.painter.clip();
    brush.painter.set_clip(layout.list.intersection(clip));
    if app.visible.is_empty() {
        empty(brush, app, layout);
    }
    for index in app.scroll.visible() {
        let row = layout.row(index);
        if !row.intersects(brush.painter.clip()) {
            continue;
        }
        highlight(brush, app, row, index);
        let process = &app.snapshot.processes[app.visible[index]];
        let cells = layout.columns.map(|area| Rect {
            y: row.y,
            height: row.height,
            ..area
        });
        name(brush, &mut app.icons, process, cells[0]);
        values(brush, process, cells, row.width);
    }
    brush.painter.set_clip(clip);
    let list = layout.list;
    let track = Rect::new(list.right() - 8, list.y + 4, 4, list.height - 8);
    super::scroll_thumb(brush, app, track, layout.scroll_px, app.scroll.max());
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
    let selection = app.motion.row(app.row(index).key, app.selected(index));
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

fn name(brush: &mut Brush, icons: &mut Icons, process: &Process, cell: Rect) {
    let icon = cell.place(22, 22, 0., 0.5);
    let theme = brush.theme;
    let id = process.name.to_ascii_lowercase();
    let themed = match id.as_str() {
        "visual studio code" => "code",
        "files" | "stilra-files" => "system-file-manager",
        "terminal" => "utilities-terminal",
        _ => &id,
    };
    if process.key.pid == std::process::id() || id == "task manager" || id == "stilra-task-man" {
        brush.frame(icon.inset(1), 6, theme.soft, None);
        symbol(brush, IconKind::Activity, icon, 18, theme.accent_text);
    } else if !brush.painter.app_icon(icons, themed, icon, 20) {
        let (glyph, ink) = match themed {
            "system-file-manager" => (IconKind::Folder, theme.accent_text),
            "utilities-terminal" | "bash" | "zsh" | "sh" | "fish" => {
                (IconKind::Terminal, theme.text1)
            }
            "pipewire" | "pulseaudio" => (IconKind::VolumeHigh, theme.text2),
            _ => match process.scope {
                Scope::System => (IconKind::Gear, theme.text3),
                Scope::Background => (IconKind::Executable, theme.text2),
                Scope::Application => (IconKind::Window, theme.accent_text),
            },
        };
        symbol(brush, glyph, icon, 20, ink);
    }
    let label = inset(cell, if cell.width < 220 { 28 } else { 34 }, 16);
    brush.label_left(&process.name, Style::new(14, 400), label, theme.text1);
}

fn status(brush: &mut Brush, process: &Process, cell: Rect, style: Style) {
    let theme = brush.theme;
    let dot = cell.place(7, 7, 0., 0.5);
    match process.status {
        "Running" => Badge::dot(brush.painter, dot, green(theme)),
        "Suspended" | "Tracing stop" => brush.frame(dot, 2, theme.accent_text, None),
        "Zombie" | "Dead" => Badge::dot(brush.painter, dot, theme.danger),
        _ => brush.frame(dot, 4, Rgba::TRANSPARENT, Some(theme.text2)),
    }
    brush.label_left(process.status, style, inset(cell, 15, 8), theme.text2);
}

fn values(brush: &mut Brush, process: &Process, cells: [Rect; 8], width: i32) {
    let theme = brush.theme;
    let style = if width >= 960 { BODY } else { SMALL };
    if !cells[1].is_empty() {
        brush.label_left(&process.key.pid.to_string(), style, cells[1], theme.text2);
    }
    status(brush, process, cells[2], style);
    let cpu = cells[3];
    brush.label_left(&percent(process.cpu), style, cpu, theme.text1);
    brush.label_left(&memory(process.memory), style, cells[4], theme.text1);
    for (cell, value) in [(cells[5], process.disk), (cells[6], process.network)] {
        if !cell.is_empty() {
            let ink = if value.unwrap_or_default() > 0. {
                theme.text1
            } else {
                theme.text3
            };
            brush.label_left(&rate(value), style, cell, ink);
        }
    }
    if !cells[7].is_empty() {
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
