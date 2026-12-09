use crate::{
    backend::kms::Pixels, effects::Scene, render::output_color::OutputColor, state::Surface,
};

use stilra_color::{ColorDescription, Input, Options, Rows, Transform};
use wm_core::layout::Rect;

pub(super) struct Output {
    dst: ColorDescription,
    ten: bool,
    options: Options,
    rows: Rows,
}

impl Output {
    pub(super) fn get(
        cache: &mut Option<Self>,
        src: ColorDescription,
        dst: ColorDescription,
        ten: bool,
        options: Options,
    ) -> &Rows {
        if cache
            .as_ref()
            .is_none_or(|o| o.dst != dst || o.ten != ten || o.options != options)
        {
            let t = Transform::from_surface(&src, &dst, options);
            let rows = (if ten { t.rows10() } else { t.rows() })
                .with_kernels(stilra_sys::color_hdr::hdr, stilra_sys::color_hdr::hdr_over);
            *cache = Some(Self {
                dst,
                ten,
                options,
                rows,
            });
        }

        &cache.as_ref().unwrap().rows
    }
}

// Every run of 64 words contains a probe. Skip the short runs between probes.
fn next_flat(row: &[u32]) -> Option<(usize, usize)> {
    let mut start = 0;

    while start + 64 <= row.len() {
        let probe = start + 63;
        let color = row[probe];
        let end = probe + 1 + row[probe + 1..].iter().take_while(|&&p| p == color).count();
        let begin = probe
            - row[start..probe]
                .iter()
                .rev()
                .take_while(|&&p| p == color)
                .count();
        if end - begin >= 64 {
            return Some((begin, end));
        }

        start = end;
    }

    None
}

fn dense_over(rows: &Rows, src: &[u32], solid: Option<u32>, dst: &mut [u32], back: Option<&[u32]>) {
    let Some(p) = solid else {
        rows.over_row(src, dst, back);
        return;
    };

    let source = [p; 128];

    for (i, chunk) in dst.chunks_mut(source.len()).enumerate() {
        let offset = i * source.len();
        rows.over_row(
            &source[..chunk.len()],
            chunk,
            back.map(|b| &b[offset..offset + chunk.len()]),
        );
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
    let src = stilra_sys::color_hdr::words(row);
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

    if !over {
        convert(src, dst, Input::Xrgb);
        return;
    }

    let mut start = 0;

    while start < dst.len() {
        let background = &backdrop.unwrap_or(dst)[start..];
        let flat = next_flat(background);
        let dense_end = start + flat.map_or(background.len(), |(begin, _)| begin);
        let flat = flat.map(|(begin, end)| (start + end, rows.backdrop(background[begin])));

        if start < dense_end {
            let span = start..dense_end;
            dense_over(
                rows,
                &src[span.clone()],
                solid,
                &mut dst[span.clone()],
                backdrop.map(|b| &b[span]),
            );
        }

        let Some((end, color)) = flat else { break };
        convert(
            &src[dense_end..end],
            &mut dst[dense_end..end],
            Input::ArgbOver(color),
        );
        start = end;
    }
}

struct ImageRows<'a> {
    raw: &'a [u8],
    solid: &'a [Option<[u8; 4]>],
    buffer: Rect,
    transform: Option<&'a Rows>,
    over: bool,
}

impl<'a> ImageRows<'a> {
    fn new(surface: &Surface, h: &'a super::Image, transform: Option<&'a Rows>) -> Self {
        Self {
            raw: &h.raw,
            solid: &h.raw_rows,
            buffer: surface.buffer_rect(),
            transform,
            over: h.path.get() == Some("over"),
        }
    }

    fn paint(&self, x: i32, y: i32, dst: &mut [u32], backdrop: Option<&[u32]>) {
        let sy = (y - self.buffer.y) as usize;
        let start = sy * self.buffer.w as usize + (x - self.buffer.x) as usize;
        let bytes = &self.raw[start * 4..(start + dst.len()) * 4];
        let solid = self.solid.get(sy).copied().flatten();
        output_row(bytes, dst, solid, self.transform, self.over, backdrop);
    }
}

// Rebuild this overlay's backdrop in cacheable memory. Earlier HDR layers
// contribute in scene order, including translucent layers below this one.
fn backdrop(
    scene: Scene<'_>,
    surface: &Surface,
    row: Rect,
    out: &mut OutputColor,
    offset: usize,
    frame: &[u8],
) {
    let options = out.options();
    let scratch = &mut out.scratch[offset..offset + row.w as usize];
    let at = (row.y as usize * scene.bounds.w as usize + row.x as usize) * 4;
    let bytes = &frame[at..at + scratch.len() * 4];

    if let Some(words) = stilra_sys::pool::pixel_words(bytes) {
        out.rows
            .xrgb2101010_at(words, scratch, row.x as usize, row.y as usize);
    } else {
        for (index, (src, dst)) in bytes
            .as_chunks::<4>()
            .0
            .iter()
            .zip(scratch.iter_mut())
            .enumerate()
        {
            out.rows.xrgb2101010_at(
                &[u32::from_le_bytes(*src)],
                std::slice::from_mut(dst),
                row.x as usize + index,
                row.y as usize,
            );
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
        let t = (h.path.get() != Some("copy")).then(|| {
            Output::get(
                &mut cache,
                h.source,
                out.description,
                lower.ten_bit,
                options,
            )
        });
        let offset = (piece.x - row.x) as usize;
        ImageRows::new(lower, h, t).paint(
            piece.x,
            piece.y,
            &mut scratch[offset..offset + piece.w as usize],
            None,
        );
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "quality backlog: group related parameters"
)]
pub(super) fn paint_rect(
    surface: &Surface,
    h: &super::Image,
    r: Rect,
    out: &mut OutputColor,
    t: Option<&Rows>,
    scene: Scene<'_>,
    frame: &[u8],
) {
    let source = ImageRows::new(surface, h, t);
    let scanout_over = source.over && matches!(out.pixels, Pixels::Scanout { .. });

    if let Some(pool) = scene.pixel_pool
        && let Some(min_rows) = super::super::parallel::min_rows(r)
    {
        let width = r.w as usize;

        let background = if scanout_over {
            // Resolve scene state on the main thread. Workers only read cached
            // backdrop rows and write each scanout row in order.
            let len = width * r.h as usize;

            if out.scratch.len() < len {
                out.scratch.resize(len, 0);
            }

            for y in r.y..r.y + r.h {
                let row = Rect::new(r.x, y, r.w, 1);
                backdrop(scene, surface, row, out, (y - r.y) as usize * width, frame);
            }

            Some(&out.scratch[..len])
        } else {
            None
        };

        let (pixels, stride) = match &mut out.pixels {
            Pixels::Memory(words) => (
                std::sync::Arc::make_mut(words).as_mut_slice(),
                scene.bounds.w as usize,
            ),
            Pixels::Scanout { map, stride, .. } => (map.words_mut(), *stride),
            Pixels::Pending(_) => unreachable!("missing scanout target"),
        };

        let x = r.x as usize;
        let bands = &mut pixels[r.y as usize * stride..(r.y + r.h) as usize * stride];
        pool.run_rows_mut(bands, stride, min_rows, |first, band| {
            for (dy, row) in band.chunks_exact_mut(stride).enumerate() {
                let dy = first + dy;
                let background = background.map(|rows| &rows[dy * width..(dy + 1) * width]);
                source.paint(r.x, r.y + dy as i32, &mut row[x..x + width], background);
            }
        });
        return;
    }

    for y in r.y..r.y + r.h {
        let row = Rect::new(r.x, y, r.w, 1);
        let pos = y as usize * scene.bounds.w as usize + r.x as usize;

        if scanout_over {
            backdrop(scene, surface, row, out, 0, frame);
        }

        let background = scanout_over.then(|| &out.scratch[..r.w as usize]);
        source.paint(r.x, y, &mut out.pixels[pos..pos + r.w as usize], background);
    }
}
