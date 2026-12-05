//! Per-kind rail widget colors from theme tokens.

use super::{Kind, Widget};
use crate::providers::Workspace;
use stilra_color::Rgba;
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
            Kind::Mode { .. } => {
                colors.fill = theme.card;
                colors.icon = theme.accent_text;
                colors.text = theme.text2;
            }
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
                Workspace::Active => {
                    colors.fill = theme.active;
                    colors.text = theme.ink;
                }
            },
            Kind::Dock(_, windows) => {
                colors.fill = if windows.focused {
                    theme.soft
                } else {
                    theme.card
                };
                colors.icon = if windows.focused {
                    theme.accent
                } else {
                    theme.text2
                };
                colors.detail = theme.text2;
            }
            Kind::Live(_) => {
                colors.fill = theme.rec;
                colors.icon = theme.on_rec;
                colors.text = theme.on_rec;
                colors.detail = theme.badge;
                colors.outline = theme.on_rec;
            }
            Kind::Launcher => {
                colors.fill = theme.card;
                colors.icon = theme.text3;
                colors.outline = theme.separator;
            }
            Kind::Status(indicator) => {
                colors.icon = if indicator.available {
                    theme.text1
                } else {
                    theme.text3
                };
                colors.detail = theme.badge;
                colors.text = if indicator.badge.is_some() {
                    theme.ink
                } else {
                    theme.text2
                };
            }
            Kind::Clock => {
                colors.text = theme.text1;
                colors.detail = theme.text2;
            }
        }

        colors
    }
}
