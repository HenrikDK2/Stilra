pub(crate) mod hdr_surface;
pub(crate) mod visibility;
use crate::state::{State, Surface};
use wm_core::layout::Rect;
mod damage;
pub(crate) mod output_color;
mod parallel;
pub use damage::Damage;
pub(crate) fn edges(r: Rect) -> [Rect; 4] {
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

fn clear_around(frame: &mut [u8], stride: usize, r: Rect, cover: Rect, color: [u8; 4]) {
    if cover.w == 0 || cover.h == 0 {
        fill(frame, stride, r, color);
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
            fill(frame, stride, gap, color);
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
        let color = if s.active {
            [218, 164, 68, 255]
        } else {
            [68, 62, 54, 255]
        };
        if EFFECTS {
            for edge in edges(tile) {
                fill(frame, stride, edge.clip(r), color)
            }
        } else {
            clear_around(frame, stride, r, r.clip(s.content()), color);
        }
    }
    if EFFECTS && prepared {
        return;
    }
    let content = s.buffer_rect();
    let area = r.clip(s.content());
    let r = content.clip(area);
    if EFFECTS && s.force_opaque && area != r {
        clear_around(frame, stride, area, r, [0, 0, 0, 255]);
    }
    if r.w == 0 || r.h == 0 {
        return;
    }
    let src_stride = s.image_w as usize * 4;
    let dst_stride = stride * 4;
    let src = (r.y - content.y) as usize * src_stride + (r.x - content.x) as usize * 4;
    let dst = r.y as usize * dst_stride + r.x as usize * 4;
    let width = r.w as usize * 4;
    let source = &s.pixels[src..];
    let target = &mut frame[dst..];
    if !EFFECTS && !s.alpha {
        wm_sys::memory::copy_opaque(target, dst_stride, source, src_stride, width, r.h as usize);
        return;
    }
    for dy in 0..r.h as usize {
        let y = r.y + dy as i32;
        let row = &source[dy * src_stride..dy * src_stride + width];
        let dest = &mut target[dy * dst_stride..dy * dst_stride + width];
        if EFFECTS
            && crate::effects::solid_effect_row(s, (y - content.y) as usize, dest, on_background)
        {
            continue;
        }
        if EFFECTS && s.effects.opacity < 100 {
            let backdrop = if on_background {
                wm_sys::opacity::Backdrop::Solid(BACKGROUND)
            } else {
                wm_sys::opacity::Backdrop::Frame
            };
            wm_sys::opacity::blend(
                dest.as_chunks_mut::<4>().0,
                row.as_chunks::<4>().0,
                backdrop,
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
        hdr_surface::plan(self);
        if self.effects_enabled {
            self.compose_scene::<true>()
        } else {
            self.compose_scene::<false>()
        }
    }
    fn compose_scene<const EFFECTS: bool>(&mut self) -> bool {
        if EFFECTS && self.dirty.is_empty() {
            return false;
        }
        let bounds = self.bounds();
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds,
        };
        if EFFECTS {
            self.backdrop.geometry(scene, &mut self.dirty);
        }
        let mut changed = false;
        let floats = if !EFFECTS && self.model.stack().next().is_some() {
            &self.surfaces[..]
        } else {
            &[]
        };
        for r in self.dirty.iter().enumerate().flat_map(|(i, r)| {
            let previous = if floats.is_empty() {
                &[]
            } else {
                self.dirty.previous(i)
            };
            visibility::pieces(r.clip(bounds), floats, previous)
        }) {
            if r.w == 0 || r.h == 0 {
                continue;
            }
            changed = true;
            let stride = self.w as usize;
            let mut painted: Option<Rect> = None;
            // Start at the highest surface that supplies every damaged pixel.
            let first = scene
                .ordered()
                .filter(|s| {
                    if !EFFECTS
                        && s.stack_root.is_some()
                        && let Some(tile) = s.rect
                    {
                        let inside = r.clip(s.content());
                        return tile.clip(r) == r
                            && (inside.w == 0
                                || inside.h == 0
                                || image_rect(s).clip(inside) == inside
                                    && visibility::opaque_image(s, inside));
                    }
                    let opaque = !s.alpha && (!EFFECTS || s.effects.opacity == 100);
                    let cached = EFFECTS && (s.effects.blur != 0 || s.effects.frost != 0);
                    (opaque || cached)
                        && s.rect.is_some_and(|tile| {
                            let image = image_rect(s);
                            image.clip(r) == r
                                || s.border && tile.clip(r) == r && image == tile.inset()
                        })
                })
                .last()
                .map(|s| s.id);
            let mut covered = first.is_some();
            for layer in -2..=2 {
                for s in scene.layer(layer) {
                    if covered {
                        covered = first != Some(s.id);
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
                        if EFFECTS || first.is_none() {
                            clear_around(&mut self.frame, stride, r, cover, BACKGROUND);
                        }
                        true
                    };
                    let prepared = EFFECTS
                        && (s.effects.blur != 0 || s.effects.frost != 0)
                        && self.backdrop.paint(
                            scene,
                            s,
                            area,
                            &mut self.frame,
                            stride,
                            &mut self.trace,
                        )
                        || EFFECTS && scene.paint_exposed(s, area, &mut self.frame, stride);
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
        output_color::convert(self);
        self.dirty.clear();
        changed
    }
}
