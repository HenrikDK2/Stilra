use crate::{
    config::Theme,
    providers::Workspace,
    widgets::{Kind, Rail, Rect},
};
pub struct Painter<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
    scale: i32,
    clip: Rect,
}
impl<'a> Painter<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32, scale: i32, clip: Rect) -> Self {
        Self {
            pixels,
            width,
            height,
            scale,
            clip,
        }
    }
    fn round(&mut self, r: Rect, radius: i32, rgba: u32, stroke: i32) {
        let s = self.scale;
        let x0 = r.x.max(self.clip.x).max(0) * s;
        let y0 = r.y.max(self.clip.y).max(0) * s;
        let x1 = (r.x + r.w).min(self.clip.x + self.clip.w).min(self.width) * s;
        let y1 = (r.y + r.h).min(self.clip.y + self.clip.h).min(self.height) * s;
        if x1 <= x0 || y1 <= y0 || rgba & 255 == 0 {
            return;
        }
        let a = rgba & 255;
        let src = [rgba >> 8 & 255, rgba >> 16 & 255, rgba >> 24, 255].map(|c| (c * a + 127) / 255);
        let inside = |x: i32, y: i32, inset: i32| {
            let (w, h) = ((r.w - 2 * inset) * s, (r.h - 2 * inset) * s);
            let (x, y) = (x - (r.x + inset) * s, y - (r.y + inset) * s);
            if x < 0 || y < 0 || x >= w || y >= h {
                return false;
            }
            let rad = ((radius - inset).max(0) * s).min(w / 2).min(h / 2);
            let dx = (rad - x - 1).max(x - w + rad).max(0);
            let dy = (rad - y - 1).max(y - h + rad).max(0);
            dx * dx + dy * dy <= rad * rad
        };
        for y in y0..y1 {
            for x in x0..x1 {
                if inside(x, y, 0) && (stroke == 0 || !inside(x, y, stroke)) {
                    let p = &mut self.pixels[(y * self.width * s + x) as usize];
                    let dst = *p;
                    *p = src.iter().enumerate().fold(0, |v, (i, c)| {
                        v | ((c + ((dst >> (i * 8) & 255) * (255 - a) + 127) / 255) << (i * 8))
                    });
                }
            }
        }
    }
    pub fn rail(&mut self, rail: &Rail, t: &Theme) {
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
            match w.kind {
                Kind::Cell(Workspace::Occupied) => {
                    self.round(Rect::new(r.x + r.w - 7, r.y + 3, 4, 4), 2, t.text2, 0)
                }
                Kind::Cell(Workspace::Empty) | Kind::Launcher => {
                    self.round(r, radius, t.separator, 1)
                }
                Kind::Dock(focused, count) if count > 0 => {
                    let h = if focused { 20 } else { 6 };
                    self.round(
                        Rect::new(1, r.y + (r.h - h) / 2, 3, h),
                        2,
                        if focused { t.accent } else { t.text2 },
                        0,
                    );
                    if count > 1 {
                        self.round(Rect::new(1, r.y + r.h / 2 - 9, 3, 4), 2, t.text2, 0)
                    }
                }
                Kind::Status(available, index) => {
                    let cy = r.y + r.h / 2;
                    self.round(
                        Rect::new(29, cy - 4, 14, 8),
                        3,
                        if available { t.text2 } else { t.text3 },
                        2,
                    );
                    if index == 6 {
                        self.round(Rect::new(43, cy - 8, 6, 6), 3, t.badge, 0)
                    }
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
