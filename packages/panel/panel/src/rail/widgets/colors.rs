//! Per-kind rail widget colors from theme tokens.

use super::{Kind, Widget};
use crate::providers::Workspace;
use stilra_color::Rgba;
use stilra_raster::IconKind;
use stilra_ui::Theme;

#[derive(Default, PartialEq)]
pub struct Colors {
    pub fill: Rgba,
    pub text: Rgba,
    pub icon: Rgba,
    pub detail: Rgba,
    pub outline: Rgba,
}

impl Widget {
    pub fn colors(&self, theme: &Theme) -> Colors {
        let mut colors = Colors::default();

        match self.kind {
            Kind::Hidden => {}
            Kind::Cell(state) => match state {
                Workspace::Empty => {
                    colors.fill = theme.empty;
                    colors.text = theme.text3;
                    colors.outline = theme.separator;
                }
                Workspace::Occupied => {
                    colors.fill = theme.occupied;
                    colors.text = theme.text1;
                    colors.detail = theme.text2;
                }
                Workspace::Urgent => {
                    colors.fill = theme.occupied;
                    colors.text = theme.danger;
                    colors.detail = theme.danger;
                }
                Workspace::Active => {
                    colors.fill = theme.active;
                    colors.text = theme.ink;
                }
            },
            Kind::Dock(windows) => {
                colors.fill = if windows.focused {
                    theme.soft
                } else {
                    theme.card
                };
                colors.icon = if windows.urgent {
                    theme.danger
                } else if windows.focused {
                    theme.accent
                } else {
                    theme.text2
                };
                colors.detail = if windows.urgent {
                    theme.danger
                } else {
                    theme.text2
                };
            }
            Kind::Live(_) => {
                colors.fill = theme.rec;
                colors.icon = theme.on_rec;
                colors.text = theme.on_rec;
                colors.detail = theme.badge;
                colors.outline = theme.on_rec;
            }
            Kind::Status(indicator) => {
                // Accent only marks state: active is accent, off is dim, the chevron is
                // a plain affordance. `detail` colors rings and dots, `outline` ring tracks.
                colors.icon = match indicator.icon {
                    IconKind::ChevronRight => theme.text3,
                    IconKind::Battery { level, charging } if level < 15 && !charging => {
                        theme.danger
                    }
                    _ if indicator.available => theme.accent_text,
                    _ => theme.text3,
                };
                colors.detail = theme.accent;
                colors.outline = theme.track;
            }
            Kind::Clock => {
                colors.text = theme.text1;
                colors.detail = theme.text2;
            }
            Kind::Layout(_) => colors.text = theme.accent_text,
            Kind::Tray(_) => {
                colors.fill = theme.card;
                colors.icon = theme.text2;
            }
        }

        colors
    }
}
