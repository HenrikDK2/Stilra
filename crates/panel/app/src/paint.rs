mod cards;
mod detail;
mod drawer;
use crate::{
    Content,
    providers::Workspace,
    text::Style,
    dock::AppIcon,
    widgets::{Colors, FIRST_DOCK_WIDGET, Kind, Rail, Rect, Widget},
};

use shared_icons::Icons;
use shared_raster::{Canvas, Color, FillRule, Icon, IconKind, Mask, Path, Rect as Clip};
use std::collections::BTreeMap;

/// Logical size of an app icon inside its 44 px dock tile.
const DOCK_ICON_SIZE: i32 = 32;

#[derive(Default)]
pub struct Shapes {
    notch: Option<Mask>,
    icons: BTreeMap<(usize, u8), Icon>,
    shadow: crate::shadow::RailShadow,
    masks: BTreeMap<(i32, i32, i32, i32), Mask>,
}

pub struct Painter<'a> {
    canvas: Canvas<'a>,
    shapes: &'a mut Shapes,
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
        let stride = (width * scale) as usize;
        let mut canvas = Canvas::new(pixels, stride as u32, (height * scale) as u32, stride);
        canvas.set_clip(Clip::new(
            clip.x * scale,
            clip.y * scale,
            (clip.w * scale) as u32,
            (clip.h * scale) as u32,
        ));
        Self {
            canvas,
            shapes,
            clip,
            scale,
            height,
        }
    }

    fn round(&mut self, rect: Rect, radius: i32, rgba: u32, stroke: i32) {
        if rgba & 255 == 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }

        let width = rect.w * self.scale;
        let height = rect.h * self.scale;
        let radius = radius * self.scale;
        let stroke = stroke * self.scale;
        let mask = self
            .shapes
            .masks
            .entry((width, height, radius, stroke))
            .or_insert_with(|| {
                let mut path = Path::new();
                path.rounded_rect(0., 0., width as f32, height as f32, [radius as f32; 4]);

                if stroke > 0 {
                    path.rounded_rect(
                        stroke as f32,
                        stroke as f32,
                        (width - 2 * stroke) as f32,
                        (height - 2 * stroke) as f32,
                        [(radius - stroke).max(0) as f32; 4],
                    );
                }

                let mut mask = Mask::new(width as usize, height as usize);
                mask.fill(&path, FillRule::EvenOdd);
                mask
            });
        self.canvas.composite(
            mask,
            rect.x * self.scale,
            rect.y * self.scale,
            Color::from_rgba(rgba),
        );
    }

    fn icon(&mut self, index: usize, kind: IconKind, rect: Rect, size: i32, color: u32) {
        let size = size.min(rect.w).min(rect.h);
        let x = rect.x + (rect.w - size) / 2;
        let y = rect.y + (rect.h - size) / 2;
        let extent = (size * self.scale) as u32;

        // Keep each speaker shape across level changes. The rasterizer also
        // checks its pixel extent, so output-scale changes remain correct.
        let variant = match kind {
            IconKind::VolumeLow => 1,
            IconKind::VolumeHigh => 2,
            _ => 0,
        };

        self.shapes
            .icons
            .entry((index, variant))
            .or_default()
            .paint(
                &mut self.canvas,
                kind,
                Clip::new(x * self.scale, y * self.scale, extent, extent),
                Color::from_rgba(color),
            );
    }

    /// Theme icon when cached, else the built-in symbol, else a generic glyph.
    fn dock_icon(
        &mut self,
        index: usize,
        rect: Rect,
        app: (AppIcon, &str),
        icons: &mut Icons,
        glyph: u32,
    ) {
        let (art, app_id) = app;
        let scale = self.scale;
        let x = rect.x + (rect.w - DOCK_ICON_SIZE) / 2;
        let y = rect.y + (rect.h - DOCK_ICON_SIZE) / 2;

        if let Some(raster) = icons.get(app_id, DOCK_ICON_SIZE as u32, scale as u32) {
            let side = raster.side as usize;
            self.canvas
                .draw_premultiplied(&raster.pixels, side, side, x * scale, y * scale);

            return;
        }

        let tile = Clip::new(
            rect.x * scale,
            rect.y * scale,
            (rect.w * scale) as u32,
            (rect.h * scale) as u32,
        );

        if !art.draw(&mut self.canvas, tile) {
            self.icon(index, IconKind::GridLauncher, rect, 20, glyph);
        }
    }

    fn status_rects(rect: Rect, indicator: crate::providers::Indicator) -> (Rect, Rect) {
        if indicator.badge.is_some() {
            let size = 15.min(rect.h);
            return (rect, Rect::new(rect.x + rect.w - size, rect.y, size, size));
        }

        let icon_height = rect.h * 2 / 3;

        (
            Rect::new(rect.x, rect.y, rect.w, icon_height),
            Rect::new(rect.x, rect.y + icon_height, rect.w, rect.h - icon_height),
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
                Rect::new(rect.x + 5, rect.y, 16, rect.h),
                16,
                colors.icon,
            ),
            Kind::Launcher => {
                self.round(rect, radius, colors.outline, 1);
                self.icon(index, IconKind::GridLauncher, rect, 20, colors.icon);
            }
            Kind::Cell(Workspace::Occupied) => self.round(
                Rect::new(rect.x + rect.w - 7, rect.y + 3, 4, 4),
                2,
                colors.detail,
                0,
            ),
            Kind::Cell(Workspace::Empty) => self.round(rect, radius, colors.outline, 1),
            Kind::Dock(_, windows) if windows.count > 0 => {
                let h = if windows.focused { 20 } else { 6 };
                self.round(
                    Rect::new(1, rect.y + (rect.h - h) / 2, 3, h),
                    2,
                    colors.icon,
                    0,
                );

                if windows.count > 1 {
                    self.round(
                        Rect::new(1, rect.y + rect.h / 2 - 9, 3, 4),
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
        origin: Option<panel_protocol::panel::wm_panel_v1::Origin>,
    ) {
        use panel_protocol::panel::wm_panel_v1::Origin;
        let theme = &content.config.theme;
        let glass = Rect::new(0, 0, 72, self.height);
        self.shapes
            .shadow
            .draw(&mut self.canvas, self.height, self.scale, theme.shadow);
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
            if matches!(widget.kind, Kind::Hidden) || !self.clip.intersects(widget.paint_bounds()) {
                continue;
            }

            let mut colors = widget.colors(theme);

            if matches!(widget.kind, Kind::Clock) && origin == Some(Origin::Clock) {
                colors.fill = theme.soft;
            }

            let rect = widget.rect;

            let radius = match widget.kind {
                Kind::Dock(..) | Kind::Clock => 14,
                _ => 8,
            };

            self.round(rect, radius, colors.fill, 0);

            if let Kind::Dock(art, _) = widget.kind {
                let app_id = &content.config.dock[i - FIRST_DOCK_WIDGET];
                self.dock_icon(i, rect, (art, app_id), &mut content.icons, colors.icon);
            }

            self.decoration(i, widget, &colors, radius);
            let mut label = |text, style, rect: Rect, color| {
                if let Some(label) = content.text.label(text, style, rect.h, self.scale) {
                    label.draw(&mut self.canvas, rect, color, self.scale);
                }
            };

            match widget.kind {
                Kind::Mode { floating } => label(
                    if floating { "FLOAT" } else { "TILE" },
                    Style::Mode,
                    Rect::new(rect.x + 22, rect.y, rect.w - 24, rect.h),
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
                        if let Some(label) =
                            content
                                .text
                                .shortened(value, Style::Date, caption, self.scale)
                        {
                            label.draw(&mut self.canvas, caption, colors.text, self.scale);
                        }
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
                            rect.y + rect.h * top / 70,
                            rect.w,
                            (rect.h * height / 70).max(1),
                        )
                    };

                    label(hour, Style::Time, band(0, 22), colors.text);
                    label(&clock.minute, Style::Time, band(22, 22), colors.text);
                    label(&clock.date, Style::Date, band(49, 16), colors.detail);
                }
                _ => {}
            }

            if rail.hover == Some(i) {
                self.round(rect, radius, theme.hover, 0)
            }

            if rail.focus == Some(i) {
                self.round(rect.inset(-4), radius + 4, theme.focus, 2)
            }
        }
    }
}
