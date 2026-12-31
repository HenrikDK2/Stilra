use stilra_ui::Rect;
use stilra_wlclient::{Size, still::Still};

#[inline]
pub fn extent(size: Size) -> Rect {
    Rect::new(0, 0, size.width as i32, size.height as i32)
}

#[inline]
pub fn blit(
    pixels: &mut [u32],
    size: Size,
    dest: Rect,
    source: &Still,
    data: &[u32],
    source_rect: Rect,
) {
    let area = dest.intersection(extent(size));

    if area.is_empty() || source_rect.is_empty() {
        return;
    }

    let stride = size.width as usize;
    let source_width = source.size.width as usize;

    if dest.width == source_rect.width && dest.height == source_rect.height {
        let width = area.width as usize;
        let source_x = (area.x - dest.x + source_rect.x) as usize;

        for y in area.y..area.bottom() {
            let offset = y as usize * stride + area.x as usize;
            let source_offset = (y - dest.y + source_rect.y) as usize * source_width + source_x;
            let row = &mut pixels[offset..offset + width];
            row.copy_from_slice(&data[source_offset..source_offset + width]);
        }

        return;
    }

    // Sample within the same half-open source rectangle sent to the encoder.
    let sample = |p: i32, width: i32, src: i32| {
        p as usize * src.saturating_sub(1) as usize / (width - 1).max(1) as usize
    };
    for y in area.y..area.bottom() {
        let source_y = source_rect.y as usize + sample(y - dest.y, dest.height, source_rect.height);

        for x in area.x..area.right() {
            let source_x =
                source_rect.x as usize + sample(x - dest.x, dest.width, source_rect.width);
            pixels[y as usize * stride + x as usize] = data[source_y * source_width + source_x];
        }
    }
}

#[inline]
pub fn copy_shaded(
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
#[inline]
pub fn shaded_row(dest: &mut [u32], source: &[u32], (x, y): (i32, i32), visible: Rect) {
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

#[inline]
fn dim_copy(dest: &mut [u32], source: &[u32]) {
    for (pixel, original) in dest.iter_mut().zip(source) {
        *pixel = dimmed(*original);
    }
}

#[inline]
pub fn shade(pixels: &mut [u32], size: Size, visible: Rect) {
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

#[inline]
fn dim(pixels: &mut [u32]) {
    for pixel in pixels {
        *pixel = dimmed(*pixel);
    }
}

#[inline]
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

    #[test]
    fn scaled_preview_samples_the_exported_crop_endpoints() {
        let source = Still {
            size: Size::new(2560, 1),
            pixels: (0..2560).collect(),
        };
        let bounds = Rect::new(0, 0, 1706, 1);
        let crop = Rect::new(1500, 0, 206, 1);
        let size = Size::new(2559, 1);
        let mut buffer = vec![0; 2559];
        let dest = crate::selection::preview_rect(crop, bounds, size);
        blit(
            &mut buffer,
            size,
            dest,
            &source,
            &source.pixels,
            crate::selection::pixel_rect(crop, bounds, &source),
        );
        assert_eq!(&buffer[2249..2251], &[0, 2251]);
        assert_eq!(buffer[2558], 2559);
    }
}
