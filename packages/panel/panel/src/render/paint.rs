#[path = "../rail/paint/app_menu.rs"]
mod app_menu;
#[path = "../dashboard/paint/calendar.rs"]
mod calendar;
#[path = "../dashboard/paint/card.rs"]
mod card;
#[path = "../dashboard/paint/detail.rs"]
mod detail;
#[path = "../rail/paint/dock_icon.rs"]
mod dock_icon;
#[path = "../dashboard/paint/drawer.rs"]
mod drawer;
#[path = "../rail/paint/tray.rs"]
mod tray;

pub use card::CardView;
pub use drawer::Marks;
#[path = "../dashboard/paint/live.rs"]
mod live;
#[path = "../status/paint/status.rs"]
mod status;
use crate::{
    Content,
    providers::Workspace,
    text::Style,
    widgets::{Colors, Kind, Rail, Widget},
};

use stilra_color::Rgba;
use stilra_raster::IconKind;
use stilra_ui::{
    Brush, Rect, Text, Theme,
    interact::State,
    widgets::{Button, IconButton},
};

/// Rail width in logical pixels; also its exclusive zone.
pub const RAIL_WIDTH: i32 = 72;

/// Retained rasterizations of one panel surface.
#[derive(Default)]
pub struct Shapes {
    ui: stilra_ui::Shapes,
}

pub struct Painter<'a> {
    ui: stilra_ui::Painter<'a>,
    clip: Rect,
    scale: stilra_ui::Scale,
    height: i32,
}

impl<'a> Painter<'a> {
    pub fn new(
        pixels: &'a mut [u32],
        width: i32,
        height: i32,
        scale: stilra_ui::Scale,
        clip: Rect,
        shapes: &'a mut Shapes,
    ) -> Self {
        let Shapes { ui } = shapes;

        Self {
            ui: stilra_ui::Painter::new(pixels, (width, height), scale, ui).with_clip(clip),
            clip,
            scale,
            height,
        }
    }

    /// Paint bundle for toolkit widgets over this surface.
    pub(crate) fn brush<'b>(&'b mut self, text: &'b mut Text, theme: &'b Theme) -> Brush<'b, 'a> {
        self.ui.widgets(text, theme)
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

    fn decoration(
        &mut self,
        index: usize,
        widget: &Widget,
        colors: &Colors,
        radius: i32,
        drawer_open: bool,
    ) {
        let rect = widget.rect;

        match widget.kind {
            Kind::Cell(Workspace::Occupied | Workspace::Urgent) => self.round(
                Rect::new(rect.x + rect.width - 10, rect.y + 6, 4, 4),
                2,
                colors.detail,
                0,
            ),
            Kind::Cell(Workspace::Empty) => self.round(rect, radius, colors.outline, 1),
            Kind::Dock(windows) if windows.count > 0 => {
                let all_minimized = windows.minimized == windows.count;

                let h = if windows.focused || all_minimized {
                    20
                } else {
                    6
                };
                self.round(
                    Rect::new(1, rect.y + (rect.height - h) / 2, 3, h),
                    2,
                    colors.icon,
                    i32::from(all_minimized),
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
                self.status_cell(index, rect, indicator, colors, drawer_open);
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
        // Flush with the screen edge: square glass, one border line on the inner edge.
        let glass = Rect::new(0, 0, RAIL_WIDTH, self.height);
        self.round(glass, 0, theme.glass, 0);
        self.round(
            Rect::new(RAIL_WIDTH - 1, 0, 1, self.height),
            0,
            theme.border,
            0,
        );

        if rail.separator.width > 0 {
            self.round(rail.separator, 0, theme.separator, 0);
        }

        self.round(rail.indicator_line, 0, theme.separator, 0);
        let drawer_open = origin == Some(Origin::Status);

        for (i, widget) in rail.widgets.iter().enumerate() {
            if widget.invisible() || !self.clip.intersects(widget.paint_bounds()) {
                continue;
            }

            let mut colors = widget.colors(theme);

            let chevron = matches!(
                widget.kind,
                Kind::Status(indicator) if indicator.icon == IconKind::ChevronRight
            );

            if (matches!(widget.kind, Kind::Clock) && calendar_open) || (chevron && drawer_open) {
                colors.fill = theme.soft;
            }

            let rect = widget.rect;

            let radius = match widget.kind {
                Kind::Dock(_) | Kind::Clock => 14,
                Kind::Live(_) => 16,
                Kind::Cell(_) => widget.rect.height / 2,
                _ => 8,
            };

            let indicator = matches!(
                widget.kind,
                Kind::Status(_) | Kind::Layout(_) | Kind::Tray(_) | Kind::Clock
            );

            let tile = if indicator {
                IconButton::flat_tile(rect).fill(colors.fill)
            } else {
                Button::tile(rect, colors.fill).radius(radius)
            };
            let state = State {
                focus: rail.focus.current() == Some(i),
                ..rail.pointer.state(i)
            };

            let mut brush = self.brush(&mut content.text, theme);
            tile.backdrop(&mut brush, state);

            if indicator {
                tile.hover(&mut brush, state);
            }

            self.app_icon(
                rail,
                i,
                (&mut content.icons, &mut content.text),
                colors.icon,
            );

            if let Kind::Tray(id) = widget.kind {
                self.tray_icon(
                    content.services.tray.as_ref(),
                    (&mut content.icons, &mut content.text),
                    id,
                    rect,
                    &colors,
                );
            }

            self.decoration(i, widget, &colors, radius, drawer_open);

            self.live_chip(&mut content.text, theme, widget, rail.live_open);

            let mut brush = self.brush(&mut content.text, theme);

            match widget.kind {
                Kind::Cell(_) => {
                    let numbers = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
                    let number = rail.workspace_at(i).unwrap_or(1);
                    brush.label(numbers[number - 1], Style::Workspace, rect, colors.text);
                }
                Kind::Clock => {
                    let clock = &content.clock;

                    let hour = if content.config.clock12 {
                        &clock.hour12
                    } else {
                        &clock.hour24
                    };

                    paint_clock(&mut brush, rail.compact, rect, hour, &clock.minute, &colors);
                }
                Kind::Layout(layout) => {
                    brush.label(layout.as_str(), Style::Caption, rect, colors.text);
                }
                _ => {}
            }

            if !indicator {
                tile.hover(&mut brush, state);
            }

            tile.focus(&mut brush, state);
        }
    }
}

fn paint_clock(
    brush: &mut Brush<'_, '_>,
    compact: bool,
    rect: Rect,
    hour: &str,
    minute: &str,
    colors: &Colors,
) {
    if compact {
        // The minute reading provides at most two ASCII digits per field.
        let mut time = [b':'; 5];
        time[..hour.len()].copy_from_slice(hour.as_bytes());
        time[hour.len() + 1..hour.len() + 3].copy_from_slice(minute.as_bytes());
        let label = std::str::from_utf8(&time[..hour.len() + 3]).unwrap_or_default();
        brush.label(label, Style::CompactTime, rect, colors.text);
    } else {
        let half = rect.height / 2;
        let hours = Rect::new(rect.x, rect.y, rect.width, half);
        let minutes = Rect::new(rect.x, rect.y + half, rect.width, half);
        brush.label(hour, Style::Time, hours, colors.text);
        brush.label(minute, Style::Time, minutes, colors.detail);
    }
}
