use super::*;
use crate::Scope;
use stilra_ui::{icon::Icons, widgets::TreeRow};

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
    let id = process.display_name().to_ascii_lowercase();
    let themed = match id.as_str() {
        "visual studio code" => "code",
        "files" | "stilra-files" => "system-file-manager",
        "terminal" => "utilities-terminal",
        _ => &id,
    };
    let app_id = process.desktop_id().unwrap_or(themed);
    if !brush.painter.app_icon(icons, app_id, icon, 20) {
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
        let count = format!("({n})");
        let width =
            (brush.text.measure(&count, BODY) + 4).min(label.width.saturating_sub(8).max(0));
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
        brush.label_left(&count, BODY, badge, theme.text2);
    }
    brush.label_left(
        process.display_name(),
        Style::new(14, 400),
        label,
        theme.text1,
    );
    label
}
