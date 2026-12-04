/// Pixels per flat-span check; flat blocks are filled with one converted value.
const BLOCK: usize = 128;

/// Pixels compared at once inside a block.
const LANES: usize = 16;

/// Rows at least this long first try a whole-row flat fill.
const MIN_FLAT_ROW: usize = 128;

// Batch mixed pixels for SIMD. Check flat spans in cache-sized pieces so
// window borders and text interrupt only their own piece.
pub(super) fn convert_spans(
    src: &[u32],
    dst: &mut [u32],
    pixel: impl Fn(u32) -> u32,
    mixed: impl Fn(&[u32], &mut [u32]),
) {
    if src.len() >= MIN_FLAT_ROW
        && src[0] == src[1]
        && src[0] == src[src.len() - 1]
        && src[0] == src[src.len() / 2]
        && src.iter().fold(0, |diff, &value| diff | (value ^ src[0])) == 0
    {
        dst.fill(pixel(src[0]));
        return;
    }

    let mut start = 0;
    let mut cached = None;

    for (index, block) in src.as_chunks::<BLOCK>().0.iter().enumerate() {
        let first = block[0];
        let flat = first == block[1]
            && block
                .as_chunks::<LANES>()
                .0
                .iter()
                .all(|lanes| *lanes == [first; LANES]);
        if !flat {
            continue;
        }

        let offset = index * BLOCK;

        if start < offset {
            mixed(&src[start..offset], &mut dst[start..offset]);
        }

        let value = match cached {
            Some((key, value)) if key == first => value,
            _ => {
                let value = pixel(first);
                cached = Some((first, value));
                value
            }
        };

        start = offset + BLOCK;
        dst[offset..start].fill(value);
    }

    if start < src.len() {
        mixed(&src[start..], &mut dst[start..]);
    }
}
