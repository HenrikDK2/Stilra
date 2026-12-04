pub(crate) mod visibility;
use crate::state::{State, Surface};
use wm_core::layout::Rect;
mod damage;
pub use damage::Damage;
fn edges(r: Rect) -> [Rect; 4] {
    [
        Rect::new(r.x, r.y, r.w, 2),
        Rect::new(r.x, r.y + r.h - 2, r.w, 2),
        Rect::new(r.x, r.y, 2, r.h),
        Rect::new(r.x + r.w - 2, r.y, 2, r.h),
    ]
}
fn fill(frame: &mut [u8], stride: usize, r: Rect, color: [u8; 4]) {
    if r.w == 0 {
        return;
    }
    for y in r.y..r.y + r.h {
        let start = (y as usize * stride + r.x as usize) * 4;
        for p in frame[start..start + r.w as usize * 4]
            .as_chunks_mut::<4>()
            .0
        {
            p.copy_from_slice(&color)
        }
    }
}
const BACKGROUND: [u8; 4] = [30, 24, 21, 255];

fn clear_around(frame: &mut [u8], stride: usize, r: Rect, cover: Rect) {
    if cover.w == 0 || cover.h == 0 {
        fill(frame, stride, r, BACKGROUND);
        return;
    }
    let right = cover.x + cover.w;
    let bottom = cover.y + cover.h;
    for gap in [
        Rect::new(r.x, r.y, r.w, cover.y - r.y),
        Rect::new(r.x, bottom, r.w, r.y + r.h - bottom),
        Rect::new(r.x, cover.y, cover.x - r.x, cover.h),
        Rect::new(right, cover.y, r.x + r.w - right, cover.h),
    ] {
        if gap.w > 0 && gap.h > 0 {
            fill(frame, stride, gap, BACKGROUND);
        }
    }
}

fn image_rect(s: &Surface) -> Rect {
    let c = s.content();
    s.buffer_rect().clip(c)
}

fn paint<const EFFECTS: bool>(
    frame: &mut [u8],
    stride: usize,
    s: &Surface,
    tile: Rect,
    r: Rect,
    on_background: bool,
    prepared: bool,
) {
    if s.border {
        for edge in edges(tile) {
            fill(
                frame,
                stride,
                edge.clip(r),
                if s.active {
                    [218, 164, 68, 255]
                } else {
                    [68, 62, 54, 255]
                },
            )
        }
    }
    if EFFECTS && prepared {return;}
    let content = s.buffer_rect();
    let r = content.clip(r).clip(s.content());
    if r.w == 0 {
        return;
    }
    for y in r.y..r.y + r.h {
        let src = ((y - content.y) as usize * s.image_w as usize + (r.x - content.x) as usize) * 4;
        let dst = (y as usize * stride + r.x as usize) * 4;
        let len = r.w as usize * 4;
        let row = &s.pixels[src..src + len];
        let dest = &mut frame[dst..dst + len];
        if EFFECTS && s.effects.opacity < 100 {
            if on_background {
                dest.as_chunks_mut::<4>().0.fill(BACKGROUND);
            }
            crate::effects::blend(
                dest.as_chunks_mut::<4>().0,
                row.as_chunks::<4>().0,
                s.effects.opacity,
                s.alpha,
            );
        } else if !s.alpha || EFFECTS && s.force_opaque {
            dest.copy_from_slice(row)
        } else if let Some(color) = s.solid_rows[(y - content.y) as usize] {
            if on_background {
                let mut out = BACKGROUND;
                let a = 255 - u16::from(color[3]);
                for i in 0..3 {
                    out[i] = color[i].saturating_add((u16::from(out[i]) * a / 255) as u8);
                }
                dest.as_chunks_mut::<4>().0.fill(out);
                continue;
            }
            if color[3] == 255 {
                for pixel in dest.as_chunks_mut::<4>().0 {
                    pixel[..3].copy_from_slice(&color[..3]);
                }
                continue;
            }
            let a = 255 - u16::from(color[3]);
            for pixel in dest.as_chunks_mut::<4>().0 {
                for i in 0..3 {
                    pixel[i] = color[i].saturating_add((u16::from(pixel[i]) * a / 255) as u8);
                }
            }
        } else {
            wm_sys::memory::blend_argb(
                dest.as_chunks_mut::<4>().0,
                row.as_chunks::<4>().0,
                on_background.then_some(BACKGROUND),
            );
        }
    }
}
impl State {
    pub fn compose(&mut self) -> bool {
        if self.effects_enabled {
            self.compose_scene::<true>()
        } else {
            self.compose_scene::<false>()
        }
    }
    fn compose_scene<const EFFECTS: bool>(&mut self) -> bool {
        let bounds = self.bounds();
        let mut changed = false;
        for r in self.dirty.iter() {
            let r = r.clip(bounds);
            if r.w == 0 || r.h == 0 {
                continue;
            }
            changed = true;
            let stride = self.w as usize;
            let mut painted: Option<Rect> = None;
            // A cached backdrop supplies all lower pixels in the covered area.
            let first = if EFFECTS {
                self.surfaces
                    .iter()
                    .rev()
                    .find(|s| {
                        (s.effects.blur != 0 || s.effects.frost != 0)
                            && (image_rect(s).clip(r) == r
                                || s.border
                                    && s.rect.is_some_and(|t| {
                                        t.clip(r) == r && image_rect(s) == t.inset()
                                    }))
                    })
                    .map(|s| (s.stack, s.id))
            } else {
                None
            };
            let mut covered = first.is_some();
            for layer in -2..=2 {
                let windows = self
                    .surfaces
                    .iter()
                    .filter(|s| s.stack == layer && s.stack_root.is_none());
                let floats = self
                    .model
                    .stack()
                    .take_while(|_| layer == 0)
                    .flat_map(|id| {
                        self.surfaces
                            .iter()
                            .filter(move |s| s.stack_root == Some(id))
                    });
                for s in windows.chain(floats) {
                    if EFFECTS && covered {
                        covered = first != Some((layer, s.id));
                        if covered {
                            continue;
                        }
                    }
                    let Some(tile) = s.rect else { continue };
                    let area = tile.clip(r);
                    if area.w == 0 || area.h == 0 {
                        continue;
                    }
                    let on_background = if let Some(prev) = painted {
                        let overlap = prev.clip(area);
                        overlap.w == 0 || overlap.h == 0
                    } else {
                        let content = s.content();
                        let cover = if content.w <= s.image_w && content.h <= s.image_h {
                            area
                        } else {
                            s.buffer_rect().clip(content).clip(area)
                        };
                        clear_around(&mut self.frame, stride, r, cover);
                        true
                    };
                    let prepared = EFFECTS
                        && (s.effects.blur != 0 || s.effects.frost != 0)
                        && self.backdrop.paint(
                            &self.surfaces,
                            s,
                            area,
                            &mut self.frame,
                            stride,
                            &mut self.trace,
                        );
                    paint::<EFFECTS>(
                        &mut self.frame,
                        stride,
                        s,
                        tile,
                        area,
                        on_background,
                        prepared,
                    );
                    painted = Some(match painted {
                        None => area,
                        Some(prev) => {
                            let x = area.x.min(prev.x);
                            let y = area.y.min(prev.y);
                            Rect::new(
                                x,
                                y,
                                (area.x + area.w).max(prev.x + prev.w) - x,
                                (area.y + area.h).max(prev.y + prev.h) - y,
                            )
                        }
                    });
                }
            }
            if painted.is_none() {
                fill(&mut self.frame, stride, r, BACKGROUND);
            }
            if let Some(banner) = &self.banner {
                banner.paint(&mut self.frame, self.w, r);
            }
        }
        self.dirty.clear();
        changed
    }
}
