use stilra_ui::Rect;

use super::Tool;

pub(super) fn apply(pixels: &mut [u32], bounds: Rect, region: Rect, width: i32, tool: Tool) {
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
    let mut line = Vec::with_capacity(area.width.max(area.height) as usize);
    for y in area.y..area.bottom() {
        let start = y as usize * stride + area.x as usize;
        let row = &mut pixels[start..start + area.width as usize];
        blur_line(&mut line, area.width, width, |x| row[x]);
        row.copy_from_slice(&line);
    }
    for x in area.x..area.right() {
        let start = area.y as usize * stride + x as usize;
        blur_line(&mut line, area.height, width, |y| {
            pixels[start + y * stride]
        });
        for (y, &pixel) in line.iter().enumerate() {
            pixels[start + y * stride] = pixel;
        }
    }
}

fn blur_line(result: &mut Vec<u32>, width: i32, radius: i32, sample: impl Fn(usize) -> u32) {
    result.clear();
    let window = 2 * radius + 1;
    let channels = |pixel: u32| [16, 8, 0].map(|shift| (pixel >> shift & 255_u32) as i32);

    let at = |x: i32| channels(sample(x.clamp(0, width - 1) as usize));
    let mut sum = [0; 3];

    for x in -radius..=radius {
        let pixel = at(x);

        for channel in 0..3 {
            sum[channel] += pixel[channel];
        }
    }

    for x in 0..width {
        let [r, g, b] = sum.map(|value| (value / window) as u32);
        result.push(0xff00_0000 | r << 16 | g << 8 | b);
        let entering = at(x + radius + 1);
        let leaving = at(x - radius);

        for channel in 0..3 {
            sum[channel] += entering[channel] - leaving[channel];
        }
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
