use crate::{
    backend::kms::Pixels, effects::Scene, render::output_color::OutputColor, state::Surface,
};
use wm_color::{ColorDescription, Input, Rows, Transform};
use wm_core::layout::Rect;

pub(super) struct Output {
    dst: ColorDescription,
    ten: bool,
    rows: Rows,
}

impl Output {
    pub(super) fn get(
        cache: &mut Option<Self>,
        src: ColorDescription,
        dst: ColorDescription,
        ten: bool,
    ) -> &Rows {
        if cache.as_ref().is_none_or(|o| o.dst != dst || o.ten != ten) {
            let t = Transform::new(&src, &dst, Default::default());
            let rows =
                (if ten { t.rows10() } else { t.rows() }).with_kernel(wm_sys::color_hdr::hdr);
            *cache = Some(Self { dst, ten, rows });
        }
        &cache.as_ref().unwrap().rows
    }
}

fn output_row(
    row: &[u8],
    dst: &mut [u32],
    solid: Option<[u8; 4]>,
    rows: Option<&Rows>,
    over: bool,
    backdrop: Option<&[u32]>,
) {
    let src = wm_sys::color_hdr::words(row);
    let solid = solid.map(u32::from_le_bytes);
    let Some(rows) = rows else {
        if let Some(p) = solid {
            dst.fill(p);
        } else {
            dst.copy_from_slice(src);
        }
        return;
    };
    let convert = |src: &[u32], dst: &mut [u32], input| {
        if let Some(p) = solid {
            let mut out = [0];
            rows.xrgb2101010(&[p], &mut out, input);
            dst.fill(out[0]);
        } else {
            rows.xrgb2101010(src, dst, input);
        }
    };
    if over {
        let mut start = 0;
        while start < dst.len() {
            let background = backdrop.unwrap_or(dst);
            let back = background[start];
            let end = start
                + background[start..]
                    .iter()
                    .position(|&p| p != back)
                    .unwrap_or(dst.len() - start);
            convert(
                &src[start..end],
                &mut dst[start..end],
                Input::ArgbOver(rows.backdrop(back)),
            );
            start = end;
        }
    } else {
        convert(src, dst, Input::Xrgb);
    }
}

fn paint_row(
    surface: &Surface,
    h: &super::Image,
    row: Rect,
    dst: &mut [u32],
    t: Option<&Rows>,
    backdrop: Option<&[u32]>,
) {
    let buffer = surface.buffer_rect();
    let sy = (row.y - buffer.y) as usize;
    let start = sy * surface.image_w as usize + (row.x - buffer.x) as usize;
    let bytes = &h.raw[start * 4..(start + row.w as usize) * 4];
    let solid = h.raw_rows.get(sy).copied().flatten();
    output_row(bytes, dst, solid, t, h.path.get() == Some("over"), backdrop);
}

// Rebuild this overlay's backdrop in cacheable memory. Earlier HDR layers
// contribute in scene order, including translucent layers below this one.
fn backdrop(scene: Scene<'_>, surface: &Surface, row: Rect, out: &mut OutputColor, frame: &[u8]) {
    let scratch = &mut out.scratch[..row.w as usize];
    let at = (row.y as usize * scene.bounds.w as usize + row.x as usize) * 4;
    let bytes = &frame[at..at + scratch.len() * 4];
    if let Some(words) = wm_sys::pool::pixel_words(bytes) {
        out.rows.xrgb2101010(words, scratch);
    } else {
        for (src, dst) in bytes.as_chunks::<4>().0.iter().zip(scratch.iter_mut()) {
            out.rows
                .xrgb2101010(&[u32::from_le_bytes(*src)], std::slice::from_mut(dst));
        }
    }
    for lower in scene.ordered().take_while(|w| w.id != surface.id) {
        let Some(h) = &lower.hdr else { continue };
        if lower.rect.is_none() || !matches!(h.path.get(), Some("copy" | "direct" | "over")) {
            continue;
        }
        let piece = row.clip(super::image_rect(lower));
        if piece.w == 0 || piece.h == 0 {
            continue;
        }
        let mut cache = h.output.borrow_mut();
        let t = (h.path.get() != Some("copy"))
            .then(|| Output::get(&mut cache, h.source, out.description, lower.ten_bit));
        let offset = (piece.x - row.x) as usize;
        paint_row(
            lower,
            h,
            piece,
            &mut scratch[offset..offset + piece.w as usize],
            t,
            None,
        );
    }
}

pub(super) fn paint_rect(
    surface: &Surface,
    h: &super::Image,
    r: Rect,
    out: &mut OutputColor,
    t: Option<&Rows>,
    scene: Scene<'_>,
    frame: &[u8],
) {
    let scanout_over = h.path.get() == Some("over") && matches!(out.pixels, Pixels::Scanout { .. });
    for y in r.y..r.y + r.h {
        let row = Rect::new(r.x, y, r.w, 1);
        let pos = y as usize * scene.bounds.w as usize + r.x as usize;
        if scanout_over {
            backdrop(scene, surface, row, out, frame);
        }
        let background = scanout_over.then(|| &out.scratch[..r.w as usize]);
        paint_row(
            surface,
            h,
            row,
            &mut out.pixels[pos..pos + r.w as usize],
            t,
            background,
        );
    }
}
