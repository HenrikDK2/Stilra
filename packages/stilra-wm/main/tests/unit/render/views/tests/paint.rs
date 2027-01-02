//! Window content and readback for the monitor scenes.
use wm_core::layout::Rect;
use wm_state::{State, Surface};

pub(crate) fn paint(surface: &mut Surface, seed: u32) {
    let (w, h) = (surface.image.w as u32, surface.image.h as u32);
    let mut pixels = wm_core::pixels::PixelStorage::new((w * h * 4) as usize);

    for (at, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at as u32 % w, at as u32 / w);
        let shade = ((x * 5) ^ (y * 3) ^ (seed * 40)) as u8;
        *pixel = if surface.image.alpha {
            [shade / 4, 20, 10, 90]
        } else {
            [shade, shade.wrapping_mul(3), 255 - shade, 255]
        };
    }

    surface.image.pixels = pixels;
}

pub(crate) fn dump(state: &mut State) -> Vec<u8> {
    let pure_hdr = state.render.output_color.is_some() && !state.mixed_hdr();
    let gpu = state.render.gpu.as_mut().unwrap();
    if pure_hdr {
        gpu.core.canvas.dump_codes().unwrap().expect("HDR codes")
    } else {
        gpu.core.canvas.dump().unwrap()
    }
}

pub(crate) fn crop(desktop: &[u8], width: usize, area: Rect) -> Vec<u8> {
    (area.y..area.y + area.h)
        .flat_map(|y| {
            let start = (y as usize * width + area.x as usize) * 4;
            desktop[start..start + area.w as usize * 4].to_vec()
        })
        .collect()
}
