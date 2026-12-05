use super::{BACKGROUND, Rect, Surface, clear_around, edges, fill};

pub(super) fn image_rect(surface: &Surface) -> Rect {
    surface.buffer_rect().clip(surface.content())
}

pub(super) fn clear_background(
    frame: &mut [u8],
    stride: usize,
    damage: Rect,
    area: Rect,
    surface: &Surface,
) {
    let content = surface.content();
    let image = image_rect(surface);

    let cover = if image == content {
        area
    } else {
        image.clip(area)
    };

    clear_around(frame, stride, damage, cover, BACKGROUND);
}

// Full damage has one rectangle. Before the first paint, the restored image is untouched.
pub(super) fn reuses_frame(
    restored: Option<u32>,
    painted: Option<Rect>,
    area: Rect,
    bounds: Rect,
    surface: &Surface,
) -> bool {
    restored == Some(surface.id)
        && painted.is_none()
        && area == bounds
        && !surface.alpha
        && !surface.border
        && surface.content() == bounds
        && surface.buffer_rect() == bounds
}

#[expect(
    clippy::too_many_arguments,
    reason = "quality backlog: group related parameters"
)]
#[expect(
    clippy::similar_names,
    reason = "quality backlog: distinguish local bindings"
)]
pub(super) fn paint<const EFFECTS: bool>(
    frame: &mut [u8],
    stride: usize,
    surface: &Surface,
    tile: Rect,
    damage: Rect,
    on_background: bool,
    prepared: bool,
) {
    paint_border::<EFFECTS>(frame, stride, surface, tile, damage);

    if EFFECTS && prepared {
        return;
    }

    if surface.solid_pixel == Some([0; 4]) && !on_background && !(EFFECTS && surface.force_opaque) {
        return;
    }

    let content = surface.buffer_rect();
    let area = damage.clip(surface.content());
    let damage = content.clip(area);

    let padded =
        area != damage && super::pad::active(surface) && (!EFFECTS || surface.full_opacity());

    if padded {
        super::pad::paint(frame, stride, surface, area, content);
    } else if EFFECTS && surface.force_opaque && area != damage {
        clear_around(frame, stride, area, damage, [0, 0, 0, 255]);
    }

    if damage.w == 0 || damage.h == 0 {
        return;
    }

    let src_stride = surface.image_w as usize * 4;
    let dst_stride = stride * 4;
    let src = (damage.y - content.y) as usize * src_stride + (damage.x - content.x) as usize * 4;
    let dst = damage.y as usize * dst_stride + damage.x as usize * 4;
    let width = damage.w as usize * 4;
    let target = &mut frame[dst..];

    if !EFFECTS && !surface.alpha {
        stilra_sys::memory::copy_opaque(
            target,
            dst_stride,
            &surface.pixels[src..],
            src_stride,
            width,
            damage.h as usize,
        );
        return;
    }

    for dy in 0..damage.h as usize {
        let y = damage.y + dy as i32;
        let dest = &mut target[dy * dst_stride..dy * dst_stride + width];

        if EFFECTS
            && crate::effects::solid_effect_row(
                surface,
                (y - content.y) as usize,
                dest,
                on_background,
            )
        {
            continue;
        }

        if surface.alpha
            && let Some(color) = surface.solid_rows[(y - content.y) as usize]
        {
            blend_solid(dest, color, on_background);
            continue;
        }

        let start = src + dy * src_stride;
        let row = &surface.pixels[start..start + width];

        if EFFECTS && !surface.full_opacity() {
            let backdrop = if on_background {
                stilra_sys::opacity::Backdrop::Solid(BACKGROUND)
            } else {
                stilra_sys::opacity::Backdrop::Frame
            };
            crate::handlers::alpha_modifier::blend(
                dest.as_chunks_mut::<4>().0,
                row.as_chunks::<4>().0,
                backdrop,
                surface.effects.opacity,
                surface.alpha_modifier.current(),
                surface.alpha && !surface.force_opaque,
            );
        } else if !surface.alpha || EFFECTS && surface.force_opaque {
            dest.copy_from_slice(row)
        } else {
            stilra_sys::memory::blend_argb(
                dest.as_chunks_mut::<4>().0,
                row.as_chunks::<4>().0,
                on_background.then_some(BACKGROUND),
            );
        }
    }
}

#[inline(never)]
fn blend_solid(dest: &mut [u8], color: [u8; 4], on_background: bool) {
    let pixels = dest.as_chunks_mut::<4>().0;

    if on_background {
        let mut out = [BACKGROUND];
        stilra_sys::memory::blend_argb(&mut out, &[color], None);
        pixels.fill(out[0]);
    } else if color[3] == 255 {
        for pixel in pixels {
            pixel[..3].copy_from_slice(&color[..3]);
        }
    } else {
        let source = [color; 128];

        for target in pixels.chunks_mut(source.len()) {
            stilra_sys::memory::blend_argb(target, &source[..target.len()], None);
        }
    }
}

fn paint_border<const EFFECTS: bool>(
    frame: &mut [u8],
    stride: usize,
    surface: &Surface,
    tile: Rect,
    damage: Rect,
) {
    if surface.border {
        let color = super::fill::premultiplied(surface.border_color);

        if color[3] < 255 {
            super::fill::blend_strips(
                frame,
                stride,
                tile,
                damage,
                surface.border_color,
                surface.border_width(),
            );
        } else if EFFECTS {
            for edge in edges(tile, surface.border_width()) {
                fill(frame, stride, edge.clip(damage), color)
            }
        } else {
            clear_around(frame, stride, damage, damage.clip(surface.content()), color);
        }
    }
}

pub(super) fn bell(frame: &mut [u8], stride: usize, damage: Rect, flash: Option<Rect>) {
    if let Some(flash) = flash {
        fill::blend_rect(
            frame,
            stride,
            damage.clip(flash),
            [255, 255, 255, crate::handlers::system_bell::ALPHA],
        );
    }
}
