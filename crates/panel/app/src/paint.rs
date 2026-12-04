use crate::{
    Content,
    providers::Workspace,
    text::Style,
    widgets::{Kind, Rail, Rect},
};
use shared_raster::{Canvas, Color, FillRule, Icon, IconKind, Mask, Path, Rect as Clip};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Shapes {
    icons: Icon,
    masks: BTreeMap<(i32, i32, i32, i32), Mask>,
}

pub struct Painter<'a> {
    canvas: Canvas<'a>,
    shapes: &'a mut Shapes,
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

    fn icon(&mut self, kind: IconKind, rect: Rect, size: i32, color: u32) {
        let size = size.min(rect.w).min(rect.h);
        let x = rect.x + (rect.w - size) / 2;
        let y = rect.y + (rect.h - size) / 2;
        let extent = (size * self.scale) as u32;
        self.shapes.icons.paint(
            &mut self.canvas,
            kind,
            Clip::new(x * self.scale, y * self.scale, extent, extent),
            Color::from_rgba(color),
        );
    }

    pub fn rail(&mut self, rail: &Rail, content: &mut Content) {
        let t = &content.config.theme;
        let glass = Rect::new(0, 0, 72, self.height);
        self.round(glass, 20, t.glass, 0);
        self.round(glass, 20, t.border, 1);
        self.round(Rect::new(20, 1, 32, 1), 0, t.highlight, 0);
        self.round(rail.status, 16, t.card, 0);
        for (i, w) in rail.widgets.iter().enumerate() {
            let r = w.rect;
            let radius = match w.kind {
                Kind::Dock(..) | Kind::Clock => 14,
                _ => 8,
            };
            self.round(r, radius, w.color(t), 0);
            if let Kind::Dock(icon, _) = w.kind {
                icon.draw(
                    &mut self.canvas,
                    Clip::new(
                        r.x * self.scale,
                        r.y * self.scale,
                        (r.w * self.scale) as u32,
                        (r.h * self.scale) as u32,
                    ),
                );
            }
            match w.kind {
                Kind::Mode { floating } => self.icon(
                    if floating {
                        IconKind::Floating
                    } else {
                        IconKind::Tile
                    },
                    Rect::new(r.x + 5, r.y, 16, r.h),
                    16,
                    t.accent_text,
                ),
                Kind::Launcher => {
                    self.round(r, radius, t.separator, 1);
                    self.icon(IconKind::GridLauncher, r, 20, t.text3);
                }
                Kind::Cell(Workspace::Occupied) => {
                    self.round(Rect::new(r.x + r.w - 7, r.y + 3, 4, 4), 2, t.text2, 0)
                }
                Kind::Cell(Workspace::Empty) => self.round(r, radius, t.separator, 1),
                Kind::Dock(_, windows) if windows.count > 0 => {
                    let h = if windows.focused { 20 } else { 6 };
                    self.round(
                        Rect::new(1, r.y + (r.h - h) / 2, 3, h),
                        2,
                        if windows.focused { t.accent } else { t.text2 },
                        0,
                    );
                    if windows.count > 1 {
                        self.round(Rect::new(1, r.y + r.h / 2 - 9, 3, 4), 2, t.text2, 0)
                    }
                }
                Kind::Status(indicator) => {
                    let color = if indicator.available {
                        t.text1
                    } else {
                        t.text3
                    };
                    self.icon(indicator.icon, r, 20, color);
                    let cy = r.y + r.h / 2;
                    if indicator.badge {
                        self.round(Rect::new(43, cy - 8, 6, 6), 3, t.badge, 0)
                    }
                }
                _ => {}
            }
            let mut label = |text, style, rect, color| {
                content
                    .text
                    .draw(&mut self.canvas, text, style, rect, color, self.scale)
            };
            match w.kind {
                Kind::Mode { floating } => label(
                    if floating { "FLOAT" } else { "TILE" },
                    Style::Mode,
                    Rect::new(r.x + 22, r.y, r.w - 24, r.h),
                    t.text2,
                ),
                Kind::Cell(state) => {
                    let numbers = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
                    let color = match state {
                        Workspace::Active => t.ink,
                        Workspace::Occupied => t.text1,
                        Workspace::Empty => t.text3,
                    };
                    label(numbers[i - 1], Style::Workspace, r, color);
                }
                Kind::Clock => {
                    let clock = &content.clock;
                    let hour = if content.config.clock12 {
                        &clock.hour12
                    } else {
                        &clock.hour24
                    };
                    let band = |top: i32, height: i32| {
                        Rect::new(r.x, r.y + r.h * top / 70, r.w, (r.h * height / 70).max(1))
                    };
                    label(hour, Style::Time, band(0, 22), t.text1);
                    label(&clock.minute, Style::Time, band(22, 22), t.text1);
                    label(&clock.date, Style::Date, band(49, 16), t.text2);
                }
                _ => {}
            }
            if rail.hover == Some(i) {
                self.round(r, radius, t.hover, 0)
            }
            if rail.focus == Some(i) {
                self.round(r.inset(-4), radius + 4, t.focus, 2)
            }
        }
    }
}
