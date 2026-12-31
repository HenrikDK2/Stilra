use stilra_ui::Rect;

use super::Tool;

/// Applies a blur or pixelate effect inside `region`, allocating a temporary line buffer if needed.
pub fn apply(pixels: &mut [u32], bounds: Rect, region: Rect, width: i32, tool: Tool) {
    let mut line = Vec::new();
    apply_with_scratch(pixels, bounds, region, width, tool, &mut line);
}

/// Applies a blur or pixelate effect inside `region`, reusing `line` as scratch storage
/// so repeated calls perform zero heap allocations once `line` has enough capacity.
pub fn apply_with_scratch(
    pixels: &mut [u32],
    bounds: Rect,
    region: Rect,
    width: i32,
    tool: Tool,
    line: &mut Vec<u32>,
) {
    let area = region.intersection(bounds);

    if area.is_empty() {
        return;
    }

    let stride = bounds.width as usize;
    let width = width.max(2);
    if tool == Tool::Pixelate {
        // Blocks never overlap. Read the center before filling a partial edge block.
        for top in (area.y..area.bottom()).step_by(width as usize) {
            let bottom = (top + width).min(area.bottom());
            let y = (top + width / 2).min(bottom - 1);
            for left in (area.x..area.right()).step_by(width as usize) {
                let right = (left + width).min(area.right());
                let x = (left + width / 2).min(right - 1);
                let color = pixels[y as usize * stride + x as usize];
                for row in top..bottom {
                    let start = row as usize * stride;
                    pixels[start + left as usize..start + right as usize].fill(color);
                }
            }
        }
        return;
    }

    // Finish each independent row or column before overwriting its samples.
    let needed = area.width.max(area.height) as usize;
    if line.capacity() < needed {
        line.reserve(needed - line.len());
    }
    for y in area.y..area.bottom() {
        let start = y as usize * stride + area.x as usize;
        let row = &mut pixels[start..start + area.width as usize];
        blur_line(line, area.width, width, |x| row[x]);
        row.copy_from_slice(line);
    }
    for x in area.x..area.right() {
        let start = area.y as usize * stride + x as usize;
        blur_line(line, area.height, width, |y| pixels[start + y * stride]);
        for (y, &pixel) in line.iter().enumerate() {
            pixels[start + y * stride] = pixel;
        }
    }
}

#[inline]
fn channels(pixel: u32) -> [i32; 3] {
    [
        ((pixel >> 16) & 255) as i32,
        ((pixel >> 8) & 255) as i32,
        (pixel & 255) as i32,
    ]
}

#[inline]
fn blur_line(result: &mut Vec<u32>, width: i32, radius: i32, sample: impl Fn(usize) -> u32) {
    result.clear();
    let window = 2 * radius + 1;
    let last = width - 1;
    let at = |x: i32| channels(sample(x.clamp(0, last) as usize));
    let mut sum = [0i32; 3];

    for x in -radius..=radius {
        let pixel = at(x);
        sum[0] += pixel[0];
        sum[1] += pixel[1];
        sum[2] += pixel[2];
    }

    // Exact fixed-point reciprocal for window <= 4096 (0 <= sum <= 255 * window).
    let use_recip = window <= 4096;
    let recip = if use_recip {
        (1u64 << 32).div_ceil(window as u64)
    } else {
        0
    };

    let avg = |value: i32| -> u32 {
        if use_recip {
            ((value as u64 * recip) >> 32) as u32
        } else {
            (value / window) as u32
        }
    };

    let interior_start = radius.min(width);
    let interior_end = (width - radius - 1).max(interior_start);

    for x in 0..interior_start {
        result.push(0xff00_0000 | avg(sum[0]) << 16 | avg(sum[1]) << 8 | avg(sum[2]));
        let entering = at(x + radius + 1);
        let leaving = at(x - radius);
        sum[0] += entering[0] - leaving[0];
        sum[1] += entering[1] - leaving[1];
        sum[2] += entering[2] - leaving[2];
    }

    for x in interior_start..interior_end {
        result.push(0xff00_0000 | avg(sum[0]) << 16 | avg(sum[1]) << 8 | avg(sum[2]));
        let entering = channels(sample((x + radius + 1) as usize));
        let leaving = channels(sample((x - radius) as usize));
        sum[0] += entering[0] - leaving[0];
        sum[1] += entering[1] - leaving[1];
        sum[2] += entering[2] - leaving[2];
    }

    for x in interior_end..width {
        result.push(0xff00_0000 | avg(sum[0]) << 16 | avg(sum[1]) << 8 | avg(sum[2]));
        let entering = at(x + radius + 1);
        let leaving = at(x - radius);
        sum[0] += entering[0] - leaving[0];
        sum[1] += entering[1] - leaving[1];
        sum[2] += entering[2] - leaving[2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_blur_keeps_edges_and_overlapping_pixelation_samples_the_result() {
        let bounds = Rect::new(0, 0, 4, 2);
        let region = Rect::new(1, -1, 5, 3);
        let mut pixels = [7, 0, 25, 50, 8, 100, 125, 150];
        let blue = |b: u32| 0xff00_0000 | b;

        apply(&mut pixels, bounds, region, 2, Tool::Blur);
        assert_eq!(
            pixels,
            [
                7,
                blue(55),
                blue(65),
                blue(75),
                8,
                blue(75),
                blue(85),
                blue(95)
            ]
        );

        apply(&mut pixels, bounds, region, 2, Tool::Pixelate);
        assert_eq!(
            pixels,
            [
                7,
                blue(85),
                blue(85),
                blue(95),
                8,
                blue(85),
                blue(85),
                blue(95)
            ]
        );
    }

    #[test]
    fn partial_blocks_preserve_sample_alpha() {
        let bounds = Rect::new(0, 0, 3, 1);
        let mut pixels = [0, 0x4010_2030, 0x8001_0203];

        apply(&mut pixels, bounds, bounds, 2, Tool::Pixelate);
        assert_eq!(pixels, [0x4010_2030, 0x4010_2030, 0x8001_0203]);
    }
}
