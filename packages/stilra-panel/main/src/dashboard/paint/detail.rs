use crate::Content;
use crate::render::text::Style;
use stilra_ui::widgets::WorkspacePreview;
use stilra_ui::{Painter, Rect};

/// Rail tooltip on the dashboard popover surface, inside the revealed `visible` rectangle.
pub fn app_tip(
    painter: &mut Painter,
    content: &mut Content,
    tip: &crate::rail::app_tip::Tip,
    visible: Rect,
) {
    let theme = &content.config.theme;

    painter
        .widgets(&mut content.text, theme)
        .shadowed_panel_glass(
            visible,
            crate::dashboard::drawer::POPOVER_RADIUS,
            crate::dashboard::drawer::POPOVER_SHADOW,
            theme.panel_popover(),
        );
    painter.set_clip(
        painter
            .clip()
            .intersection(visible.inset(crate::dashboard::drawer::POPOVER_RADIUS / 3)),
    );
    tip.widget()
        .dashboard_text(&mut painter.widgets(&mut content.text, theme), visible);
}

pub fn detail(
    painter: &mut Painter,
    rect: Rect,
    detail: crate::dashboard::popup::Detail,
    content: &mut Content,
    desktop: &crate::session::desktop::Desktop,
) {
    use crate::dashboard::popup::Detail;
    let theme = &content.config.theme;
    painter
        .widgets(&mut content.text, theme)
        .popover(rect, 0, true);
    let mut label = |value: &str, y, color| {
        let area = Rect::new(rect.x + 12, y, rect.width - 24, 24);

        painter
            .widgets(&mut content.text, theme)
            .label(value, Style::Workspace, area, color);
    };

    match detail {
        Detail::Workspace(number) => {
            label(
                if desktop.modes[number - 1] {
                    "Floating"
                } else {
                    "Tiling"
                },
                6,
                theme.text1,
            );
            label(workspace_shortcut(number), rect.height - 30, theme.text2);
            let area = Rect::new(rect.x + 40, 35, rect.width - 80, rect.height - 70);
            WorkspacePreview::new(area).paint(
                &mut painter.widgets(&mut content.text, theme),
                &desktop.sketch[number - 1],
            );
        }
        Detail::ZeroTier
        | Detail::Live
        | Detail::Calendar
        | Detail::AppTip(_)
        | Detail::AppMenu(_)
        | Detail::Previews(_)
        | Detail::Status(_) => {}
    }
}

fn workspace_shortcut(number: usize) -> &'static str {
    const SHORTCUTS: [&str; 10] = [
        "Mod+1", "Mod+2", "Mod+3", "Mod+4", "Mod+5", "Mod+6", "Mod+7", "Mod+8", "Mod+9", "Mod+0",
    ];
    SHORTCUTS[number - 1]
}

#[test]
fn workspace_hints_use_configurable_modifier() {
    for number in 1..=10 {
        assert_eq!(workspace_shortcut(number), format!("Mod+{}", number % 10));
    }
}
