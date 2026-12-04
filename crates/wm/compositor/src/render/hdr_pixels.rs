use wm_color::{ColorDescription, Transform};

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

fn pq(t: &Transform, p: [u8; 4], ten: bool) -> u32 {
    let [r, g, b] = t
        .pixel(unpack(p, ten, false).0)
        .map(|v| (v * 1023.).round() as u32);
    r << 20 | g << 10 | b
}

pub(super) fn output_row(
    row: &[u8],
    dst: &mut [u32],
    solid: Option<[u8; 4]>,
    transform: Option<&Transform>,
    ten_bit: bool,
) {
    if let Some(p) = solid {
        dst.fill(transform.map_or_else(|| u32::from_le_bytes(p), |t| pq(t, p, ten_bit)));
        return;
    }
    let src = row.as_chunks::<4>().0;
    let Some(t) = transform else {
        for (&p, d) in src.iter().zip(dst) {
            *d = u32::from_le_bytes(p);
        }
        return;
    };
    let mut last = None;
    for (&p, d) in src.iter().zip(dst) {
        let (key, v) = last.get_or_insert_with(|| (p, pq(t, p, ten_bit)));
        if *key != p {
            *key = p;
            *v = pq(t, p, ten_bit);
        }
        *d = *v;
    }
}
