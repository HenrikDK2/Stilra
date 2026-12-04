use wm_color::{ColorDescription, Input, Rows, Transform};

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
            let back = dst[start];
            let end = start
                + dst[start..]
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

pub(super) fn paint_rect(
    surface: &crate::state::Surface,
    h: &super::Image,
    r: wm_core::layout::Rect,
    frame: &mut [u32],
    stride: i32,
    t: Option<&Rows>,
) {
    let buffer = surface.buffer_rect();
    let over = h.path.get() == Some("over");
    for y in r.y..r.y + r.h {
        let sy = (y - buffer.y) as usize;
        let start = sy * surface.image_w as usize + (r.x - buffer.x) as usize;
        let row = &h.raw[start * 4..(start + r.w as usize) * 4];
        let pos = (y * stride + r.x) as usize;
        let solid = h.raw_rows.get(sy).copied().flatten();
        output_row(row, &mut frame[pos..pos + r.w as usize], solid, t, over);
    }
}
