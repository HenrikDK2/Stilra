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
    let stride = size.width as usize;
    let source_width = source.size.width as usize;

    if area == dest
        && area.width == source.size.width as i32
        && area.height == source.size.height as i32
    {
        for y in 0..area.height as usize {
            let offset = (area.y as usize + y) * stride + area.x as usize;
            pixels[offset..offset + source_width]
                .copy_from_slice(&data[y * source_width..(y + 1) * source_width]);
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
        *pixel = 0xff00_0000 | (*pixel >> 1 & 0x007f_7f7f);
    }
}
