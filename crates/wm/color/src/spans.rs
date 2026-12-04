// Batch mixed pixels for SIMD. Check flat spans in cache-sized pieces so
// window borders and text interrupt only their own piece.
pub(super) fn convert_spans(
    src: &[u32],
    dst: &mut [u32],
    pixel: impl Fn(u32) -> u32,
    mixed: impl Fn(&[u32], &mut [u32]),
) {
    if src.len() >= 128
        && src[0] == src[1]
        && src[0] == src[src.len() - 1]
        && src[0] == src[src.len() / 2]
        && src.iter().fold(0, |diff, &p| diff | (p ^ src[0])) == 0
    {
        dst.fill(pixel(src[0]));
        return;
    }
    let mut start = 0;
    let mut cached = None;
    for (index, block) in src.as_chunks::<128>().0.iter().enumerate() {
        let p = block[0];
        if p != block[1] || !block.as_chunks::<16>().0.iter().all(|v| *v == [p; 16]) {
            continue;
        }
        let offset = index * 128;
        if start < offset {
            mixed(&src[start..offset], &mut dst[start..offset]);
        }
        let value = match cached {
            Some((key, value)) if key == p => value,
            _ => {
                let value = pixel(p);
                cached = Some((p, value));
                value
            }
        };
        start = offset + 128;
        dst[offset..start].fill(value);
    }
    if start < src.len() {
        mixed(&src[start..], &mut dst[start..]);
    }
}
