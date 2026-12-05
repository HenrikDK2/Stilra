mod calendar;
mod detail;
mod dock_icon;
mod drawer;
mod live;
use crate::{
    Content,
    providers::Workspace,
    text::Style,
    widgets::{Colors, FIRST_DOCK_WIDGET, Kind, Rail, Widget},
};

use stilra_color::Rgba;
use stilra_raster::{IconKind, Mask};
use stilra_ui::{BoxShadow, Brush, Rect, Text, Theme, interact::State, widgets::Button};

/// Retained rasterizations of one panel surface.
pub struct Shapes {
    ui: stilra_ui::Shapes,
    notch: Option<Mask>,
    /// Drawn only outside the rounded glass, inside the surface. The glass
    /// interior stays transparent to the compositor so changing its opacity
    /// never reveals an underlying black fill.
    shadow: BoxShadow,
}

impl Default for Shapes {
    fn default() -> Self {
        Self {
            ui: stilra_ui::Shapes::default(),
            notch: None,
            shadow: BoxShadow::new(20).blur(25).offset(0, 18),
        }
    }
}

pub struct Painter<'a> {
    ui: stilra_ui::Painter<'a>,
    notch: &'a mut Option<Mask>,
    shadow: &'a mut BoxShadow,
    clip: Rect,
    scale: i32,
    height: i32,
}

impl<'a> Painter<'a> {
    pub fn new(
        pixels: &'a mut [u32],
        width: i32,
        height: i32,
        scale: i32,
        clip: Rect,
        shapes: &'a mut Shapes,
    ) -> Self {
        let Shapes { ui, notch, shadow } = shapes;

        Self {
            ui: stilra_ui::Painter::new(pixels, (width, height), scale, ui).with_clip(clip),
            notch,
            shadow,
            clip,
            scale,
            height,
        }
    }

    /// Paint bundle for toolkit widgets over this surface.
    fn brush<'b>(&'b mut self, text: &'b mut Text, theme: &'b Theme) -> Brush<'b, 'a> {
        Brush::new(&mut self.ui, text, theme)
    }

    /// Filled rounded rectangle, or a ring `stroke` pixels wide when positive.
    fn round(&mut self, rect: Rect, radius: i32, rgba: Rgba, stroke: i32) {
        if stroke > 0 {
            self.ui.ring(rect, radius, stroke, rgba);
        } else {
            self.ui.fill(rect, radius, rgba);
        }
    }

    /// Glyph for widget `index`; each widget keeps its rasters across frames.
    fn icon(&mut self, index: usize, kind: IconKind, rect: Rect, size: i32, color: Rgba) {
        self.ui.glyph(index, kind, rect, size, color);
    }

    fn status_rects(rect: Rect, indicator: crate::providers::Indicator) -> (Rect, Rect) {
        if indicator.badge.is_some() {
            let size = 15.min(rect.height);
            return (
                rect,
                Rect::new(rect.x + rect.width - size, rect.y, size, size),
            );
        }

        let icon_height = rect.height * 2 / 3;

        (
            Rect::new(rect.x, rect.y, rect.width, icon_height),
            Rect::new(
                rect.x,
                rect.y + icon_height,
                rect.width,
                rect.height - icon_height,
            ),
        )
    }

    fn decoration(&mut self, index: usize, widget: &Widget, colors: &Colors, radius: i32) {
        let rect = widget.rect;

        match widget.kind {
            Kind::Mode { floating } => self.icon(
                index,
                if floating {
                    IconKind::Floating
                } else {
                    IconKind::Tile
                },
                Rect::new(rect.x + 5, rect.y, 16, rect.height),
                16,
                colors.icon,
            ),
            Kind::Launcher => {
                self.round(rect, radius, colors.outline, 1);
                self.icon(index, IconKind::GridLauncher, rect, 20, colors.icon);
            }
            Kind::Cell(Workspace::Occupied) => self.round(
                Rect::new(rect.x + rect.width - 7, rect.y + 3, 4, 4),
                2,
                colors.detail,
                0,
            ),
            Kind::Cell(Workspace::Empty) => self.round(rect, radius, colors.outline, 1),
            Kind::Dock(_, windows) if windows.count > 0 => {
                let h = if windows.focused { 20 } else { 6 };
                self.round(
                    Rect::new(1, rect.y + (rect.height - h) / 2, 3, h),
                    2,
                    colors.icon,
                    0,
                );

                if windows.count > 1 {
                    self.round(
                        Rect::new(1, rect.y + rect.height / 2 - 9, 3, 4),
                        2,
                        colors.detail,
                        0,
                    )
                }
            }
            Kind::Status(indicator) => {
                let (icon, caption) = if widget.caption.is_some() {
                    Self::status_rects(rect, indicator)
                } else {
                    (rect, Rect::default())
                };
                self.icon(index, indicator.icon, icon, 20, colors.icon);

                if indicator.badge.is_some() {
                    self.round(caption, 7, colors.detail, 0)
                }
            }
            _ => {}
        }
    }

    pub fn rail(
        &mut self,
        rail: &Rail,
        content: &mut Content,
        origin: Option<stilra_panel_protocol::panel::wm_panel_v1::Origin>,
        calendar_open: bool,
    ) {
        use stilra_panel_protocol::panel::wm_panel_v1::Origin;
        let theme = &content.config.theme;
        let glass = Rect::new(0, 0, 72, self.height);
        self.shadow
            .draw(&mut self.ui, Rect::new(0, 0, 72, self.height), theme.shadow);
        self.round(glass, 20, theme.glass, 0);
        self.round(glass, 20, theme.border, 1);
        self.round(Rect::new(20, 1, 32, 1), 0, theme.highlight, 0);
        self.round(rail.separator, 0, theme.separator, 0);
        self.round(
            rail.status,
            16,
            if origin == Some(Origin::Status) {
                theme.soft
            } else {
                theme.card
            },
            0,
        );

        for (i, widget) in rail.widgets.iter().enumerate() {
            if widget.invisible() || !self.clip.intersects(widget.paint_bounds()) {
                continue;
            }

            let mut colors = widget.colors(theme);

            if matches!(widget.kind, Kind::Clock) && calendar_open {
                colors.fill = theme.soft;
            }

            let rect = widget.rect;

            let radius = match widget.kind {
                Kind::Dock(..) | Kind::Clock => 14,
                Kind::Live(_) => 16,
                _ => 8,
            };

            let tile = Button::tile(rect, colors.fill).radius(radius);
            let state = State {
                focus: rail.focus.current() == Some(i),
                ..rail.pointer.state(i)
            };

            tile.backdrop(&mut self.brush(&mut content.text, theme), state);

            if let Kind::Dock(art, _) = widget.kind {
                let app_id = &content.config.dock[i - FIRST_DOCK_WIDGET];
                self.dock_icon(i, rect, (art, app_id), &mut content.icons, colors.icon);
            }

            self.decoration(i, widget, &colors, radius);

            self.live_chip(&mut content.text, theme, widget, rail.live_open);

            let mut label = |text, style, rect: Rect, color| {
                self.ui.label(&mut content.text, text, style, rect, color);
            };

            match widget.kind {
                Kind::Mode { floating } => label(
                    if floating { "FLOAT" } else { "TILE" },
                    Style::Mode,
                    Rect::new(rect.x + 22, rect.y, rect.width - 24, rect.height),
                    colors.text,
                ),
                Kind::Cell(_) => {
                    let numbers = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
                    label(numbers[i - 1], Style::Workspace, rect, colors.text);
                }
                Kind::Status(indicator) if widget.caption.is_some() => {
                    let (_, caption) = Self::status_rects(rect, indicator);
                    let value = widget.caption.as_deref().unwrap();

                    if matches!(indicator.icon, IconKind::Play | IconKind::Pause) {
                        self.ui.label_ellipsized(
                            &mut content.text,
                            value,
                            Style::Date,
                            caption,
                            colors.text,
                        );
                    } else {
                        label(value, Style::Date, caption, colors.text);
                    }
                }
                Kind::Clock => {
                    let clock = &content.clock;

                    let hour = if content.config.clock12 {
                        &clock.hour12
                    } else {
                        &clock.hour24
                    };
                    let band = |top: i32, height: i32| {
                        Rect::new(
                            rect.x,
                            rect.y + rect.height * top / 70,
                            rect.width,
                            (rect.height * height / 70).max(1),
                        )
                    };

                    label(hour, Style::Time, band(0, 22), colors.text);
                    label(&clock.minute, Style::Time, band(22, 22), colors.text);
                    label(&clock.date, Style::Date, band(49, 16), colors.detail);
                }
                _ => {}
            }

            let mut brush = self.brush(&mut content.text, theme);

            tile.hover(&mut brush, state);
            tile.focus(&mut brush, state);
        }
    }
}
