use wm_color::{ColorDescription, Input, Rows, Transform};

pub(super) fn transform(src: ColorDescription, dst: ColorDescription) -> Transform {
    Transform::new(&src, &dst, Default::default())
}

pub(super) fn convert_run(src: &[u8], dst: &mut [u8], mut f: impl FnMut([u8; 4]) -> [u8; 4]) {
    let mut last = None;
    for (&p, d) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        let (key, result) = last.get_or_insert_with(|| (p, f(p)));
        if *key != p {
            *key = p;
            *result = f(p);
        }
        *d = *result;
    }
}

fn unpack(p: [u8; 4], ten: bool, alpha: bool) -> ([f32; 3], f32) {
    let word = u32::from_le_bytes(p);
    if ten {
        (
            [20, 10, 0].map(|shift| ((word >> shift) & 1023u32) as f32 / 1023.),
            if alpha { (word >> 30) as f32 / 3. } else { 1. },
        )
    } else {
        (
            [2, 1, 0].map(|i| f32::from(p[i]) / 255.),
            if alpha { f32::from(p[3]) / 255. } else { 1. },
        )
    }
}

pub(super) fn sdr(t: &Transform, p: [u8; 4], ten: bool, alpha: bool) -> [u8; 4] {
    let (rgb, a) = unpack(p, ten, alpha);
    if a == 0. {
        return [0; 4];
    }
    let [r, g, b] = t
        .pixel(rgb.map(|v| (v / a).min(1.)))
        .map(|v| (v * a * 255.).round() as u8);
    [b, g, r, (a * 255.).round() as u8]
}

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
            let t = transform(src, dst);
            let rows =
                (if ten { t.rows10() } else { t.rows() }).with_kernel(wm_sys::color_hdr::hdr);
            *cache = Some(Self { dst, ten, rows });
        }
        &cache.as_ref().unwrap().rows
    }
}

pub(super) fn output_row(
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
