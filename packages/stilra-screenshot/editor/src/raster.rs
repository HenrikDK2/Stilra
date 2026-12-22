use stilra_ui::Rect;
use stilra_wlclient::still::Still;

use super::{Size, extent};

pub(super) fn blit(
    pixels: &mut [u32],
    size: Size,
    dest: Rect,
    source: &Still,
    data: &[u32],
    clip: Rect,
) {
    let area = dest.intersection(clip).intersection(extent(size));

    if area.is_empty() {
        return;
    }

    let stride = size.width as usize;
    let source_width = source.size.width as usize;

    if dest.width == source.size.width as i32 && dest.height == source.size.height as i32 {
        let width = area.width as usize;
        let source_x = (area.x - dest.x) as usize;

        for y in area.y..area.bottom() {
            let offset = y as usize * stride + area.x as usize;
            let source_offset = (y - dest.y) as usize * source_width + source_x;
            let row = &mut pixels[offset..offset + width];
            row.copy_from_slice(&data[source_offset..source_offset + width]);
        }

        return;
    }

    for y in area.y..area.bottom() {
        let source_y = (y - dest.y) as usize * source.size.height as usize / dest.height as usize;

        for x in area.x..area.right() {
            let source_x = (x - dest.x) as usize * source_width / dest.width as usize;
            pixels[y as usize * stride + x as usize] = data[source_y * source_width + source_x];
        }
    }
}

pub(super) fn copy_shaded(
    pixels: &mut [u32],
    source: &[u32],
    size: Size,
    visible: Rect,
    render: Option<impl FnOnce(&mut [u32])>,
) {
    // At 1:1, render on the complete source so effects can sample beyond the
    // crop. Restore the shaded margins from the original, hiding outside marks.
    let marked = render.is_some();
    if let Some(render) = render {
        pixels.copy_from_slice(source);
        render(pixels);
    }

    let stride = size.width as usize;

    for (y, (row, source_row)) in pixels
        .chunks_exact_mut(stride)
        .zip(source.chunks_exact(stride))
        .enumerate()
    {
        if (visible.y..visible.bottom()).contains(&(y as i32)) {
            let left = visible.x as usize;
            let right = visible.right() as usize;
            dim_copy(&mut row[..left], &source_row[..left]);
            if !marked {
                row[left..right].copy_from_slice(&source_row[left..right]);
            }
            dim_copy(&mut row[right..], &source_row[right..]);
        } else {
            dim_copy(row, source_row);
        }
    }
}

/// Part of a row of the capture, from `(x, y)` on: as it is inside `visible`, else dimmed.
pub(super) fn shaded_row(dest: &mut [u32], source: &[u32], (x, y): (i32, i32), visible: Rect) {
    let end = x + dest.len() as i32;
    let (left, right) = if (visible.y..visible.bottom()).contains(&y) {
        (visible.x.clamp(x, end), visible.right().clamp(x, end))
    } else {
        (end, end)
    };
    let (left, right) = ((left - x) as usize, (right - x) as usize);

    dim_copy(&mut dest[..left], &source[..left]);
    dest[left..right].copy_from_slice(&source[left..right]);
    dim_copy(&mut dest[right..], &source[right..]);
}

fn dim_copy(dest: &mut [u32], source: &[u32]) {
    for (pixel, original) in dest.iter_mut().zip(source) {
        *pixel = dimmed(*original);
    }
}

pub(super) fn shade(pixels: &mut [u32], size: Size, visible: Rect) {
    let stride = size.width as usize;

    for (y, row) in pixels.chunks_exact_mut(stride).enumerate() {
        if (visible.y..visible.bottom()).contains(&(y as i32)) {
            dim(&mut row[..visible.x as usize]);
            dim(&mut row[visible.right() as usize..]);
        } else {
            dim(row);
        }
    }
}

fn dim(pixels: &mut [u32]) {
    for pixel in pixels {
        *pixel = dimmed(*pixel);
    }
}

fn dimmed(pixel: u32) -> u32 {
    0xff00_0000 | (pixel >> 1 & 0x007f_7f7f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_reads_the_full_frame_but_only_shows_marks_inside_the_crop() {
        let size = Size::new(4, 3);
        let source = [0xff12_3456; 12];
        let mut pixels = [0; 12];
        let crop = Rect::new(1, 1, 2, 1);

        copy_shaded(
            &mut pixels,
            &source,
            size,
            crop,
            Some(|input: &mut [u32]| {
                assert_eq!(input, source);
                input.fill(0xff00_1111);
            }),
        );

        let mut expected = [dimmed(source[0]); 12];
        expected[5..7].fill(0xff00_1111);
        assert_eq!(pixels, expected);

        copy_shaded(&mut pixels, &source, size, crop, None::<fn(&mut [u32])>);
        expected[5..7].copy_from_slice(&source[5..7]);
        assert_eq!(pixels, expected);
    }
}
