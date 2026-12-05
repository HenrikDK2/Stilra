use stilra_ui::Rect;

use super::Tool;

pub(super) fn apply(pixels: &mut [u32], bounds: Rect, region: Rect, width: i32, tool: Tool) {
    let area = region.intersection(bounds);

    if area.is_empty() {
        return;
    }

    let stride = bounds.width as usize;
    let width = width.max(2);
    let source: Vec<u32> = (area.y..area.bottom())
        .flat_map(|y| {
            let start = y as usize * stride + area.x as usize;
            pixels[start..start + area.width as usize].iter().copied()
        })
        .collect();
    let sample = |x: i32, y: i32| {
        source[(y.clamp(0, area.height - 1) * area.width + x.clamp(0, area.width - 1)) as usize]
    };

    if tool == Tool::Pixelate {
        for y in 0..area.height {
            for x in 0..area.width {
                let offset = (area.y + y) as usize * stride + (area.x + x) as usize;
                pixels[offset] =
                    sample(x / width * width + width / 2, y / width * width + width / 2);
            }
        }

        return;
    }

    let index = |x: i32, y: i32| (y * area.width + x) as usize;
    let horizontal = blur_pass(area.width, area.height, width, sample);
    let vertical = blur_pass(area.height, area.width, width, |y, x| {
        horizontal[index(x, y)]
    });

    for y in 0..area.height {
        for x in 0..area.width {
            let offset = (area.y + y) as usize * stride + (area.x + x) as usize;
            pixels[offset] = vertical[(x * area.height + y) as usize];
        }
    }
}

fn blur_pass(width: i32, height: i32, radius: i32, sample: impl Fn(i32, i32) -> u32) -> Vec<u32> {
    let mut result = Vec::with_capacity((width * height) as usize);
    let window = 2 * radius + 1;
    let channels = |pixel: u32| [16, 8, 0].map(|shift| (pixel >> shift & 255_u32) as i32);

    for y in 0..height {
        let at = |x: i32| channels(sample(x.clamp(0, width - 1), y));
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

    result
}
