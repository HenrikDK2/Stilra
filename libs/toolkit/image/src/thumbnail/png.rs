//! Non-interlaced downscales accumulate one output row at a time.
use super::{Error, Tile, average, crop_size, sum};

pub(super) fn reduce(
    bytes: &[u8],
    source: (usize, usize),
    size: (usize, usize),
    crop: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Tile, Error> {
    let _decode = stilra_trace::profile::span!("decode", [bytes.len() as u64, 0, 0, 0]);
    let (width, height) = size;
    let (cw, ch) = crop_size(source, size, crop);
    let (left, top) = ((source.0 - cw) / 2, (source.1 - ch) / 2);
    let mut pixels = Vec::new();
    let mut sums = Vec::new();
    let mut out = 0;
    let fallback = crate::png::read(
        bytes,
        Some(&mut |y, row| {
            if y % 16 == 0 && cancelled() {
                return Err("thumbnail cancelled");
            }
            if y < top || y >= top + ch {
                return Ok(());
            }
            if sums.is_empty() {
                sums.resize(width, [0u64; 4]);
                pixels.reserve_exact(width * height);
            }
            let end = top + (out + 1) * ch / height;
            let lines = end - (top + out * ch / height);
            for (x, total) in sums.iter_mut().enumerate() {
                let first = left + x * cw / width;
                let last = left + (x + 1) * cw / width;
                sum(total, &row[first..last]);
                if y + 1 == end {
                    pixels.push(average(std::mem::take(total), (last - first) * lines));
                }
            }
            out += usize::from(y + 1 == end);
            Ok(())
        }),
    )?;
    let pixels = if let Some(image) = fallback {
        super::resize(&image, size, crop)
    } else {
        if out != height {
            return Err("invalid PNG");
        }
        stilra_sys::opt_active!("image-png-rows");
        pixels.into_boxed_slice()
    };
    Ok(Tile {
        size,
        pixels,
        source_pixels: source.0 * source.1,
    })
}
