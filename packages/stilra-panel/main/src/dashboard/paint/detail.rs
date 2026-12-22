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
            const SHORTCUTS: [&str; 10] = [
                "Super+1", "Super+2", "Super+3", "Super+4", "Super+5", "Super+6", "Super+7",
                "Super+8", "Super+9", "Super+0",
            ];
            label(
                if desktop.modes[number - 1] {
                    "Floating"
                } else {
                    "Tiling"
                },
                6,
                theme.text1,
            );
            label(SHORTCUTS[number - 1], rect.height - 30, theme.text2);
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
