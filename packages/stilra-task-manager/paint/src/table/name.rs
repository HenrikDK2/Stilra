use super::*;
use crate::Scope;
use stilra_ui::{icon::Icons, widgets::TreeRow};
use task_views::table::icons::{SIDE as ICON_SIDE, themed_name_into};

pub(super) fn paint<'a>(
    brush: &mut Brush,
    icons: &mut Icons,
    process: &'a Process,
    kind: &Kind,
    mut cell: Rect,
    disclosure: Option<f32>,
) -> (Rect, Style, &'a str) {
    let tree = disclosure.is_some();
    if tree {
        cell = inset(cell, -8, 0);
    }
    let line = TreeRow::new(cell);
    if let Kind::Member(branch) = kind {
        let area = line.branch(brush, branch.depth, branch.continuing, branch.last);
        let name = if branch.depth == 0 {
            "Main process"
        } else {
            &process.name
        };
        let label = inset(area, 0, 12);
        brush.label_left(
            name,
            BODY,
            label,
            brush.theme.text1.lerp(brush.theme.text2, 0.5),
        );
        (label, BODY, name)
    } else {
        let count = if let Kind::Group(summary) = kind {
            line.disclosure(brush, disclosure.unwrap_or_default());
            Some(summary.count)
        } else {
            None
        };
        let area = if tree { line.content() } else { cell };
        let label = application(brush, icons, process, area, count, tree);
        (label, Style::new(14, 400), process.display_name())
    }
}

fn application(
    brush: &mut Brush,
    icons: &mut Icons,
    process: &Process,
    cell: Rect,
    count: Option<usize>,
    tree: bool,
) -> Rect {
    let side = if tree { 20 } else { 22 };
    let icon = cell.place(side, side, 0., 0.5);
    let theme = brush.theme;
    // The themed name is only needed without a desktop id or for the glyph fallback.
    let mut themed_buf = crate::format::StackBuf::<128>::new();
    let mut themed_val: Option<&str> = None;
    let app_id = match process.desktop_id() {
        Some(id) => id,
        None => {
            let s = themed_name_into(process, &mut themed_buf);
            themed_val = Some(s);
            s
        }
    };
    if !brush.painter.app_icon(icons, app_id, icon, ICON_SIDE) {
        let themed = match themed_val {
            Some(s) => s,
            None => themed_name_into(process, &mut themed_buf),
        };
        let (glyph, ink) = match themed {
            "task manager" | "stilra-task-man" => (IconKind::Activity, theme.accent_text),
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
    let padding = if tree {
        32
    } else if cell.width < 220 {
        28
    } else {
        34
    };
    let mut label = inset(cell, padding, 16);
    if let Some(n) = count {
        let mut buffer = [0; 22];
        let count = badge_text(n, &mut buffer);
        let width = (brush.text.measure(count, BODY) + 4).min(label.width.saturating_sub(8).max(0));
        let text_width = brush
            .text
            .measure(process.display_name(), Style::new(14, 400));
        label.width = (label.width - width - 8).max(0);
        let badge = Rect::new(
            label.x + text_width.min(label.width) + 8,
            label.y,
            width,
            label.height,
        );
        brush.label_left(count, BODY, badge, theme.text2);
    }
    brush.label_left(
        process.display_name(),
        Style::new(14, 400),
        label,
        theme.text1,
    );
    label
}

/// "(n)" in a stack buffer: the grouped-row badge needs no heap String.
fn badge_text(mut n: usize, buffer: &mut [u8; 22]) -> &str {
    let mut start = buffer.len() - 1;
    buffer[start] = b')';
    loop {
        start -= 1;
        buffer[start] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    start -= 1;
    buffer[start] = b'(';
    std::str::from_utf8(&buffer[start..]).unwrap_or_default()
}

#[cfg(test)]
#[test]
fn badge_text_matches_format() {
    for n in [0, 7, 10, 99, 12_345, usize::MAX] {
        let mut buffer = [0; 22];
        assert_eq!(badge_text(n, &mut buffer), format!("({n})"));
    }
}
