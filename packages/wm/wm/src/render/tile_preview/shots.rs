//! Design frames of the drop zone on the CPU path. Set `TILE_PREVIEW_SHOTS=<dir>`
//! to write PPMs (`scripts/dev/ppm2png` converts them); otherwise nothing happens.

use super::{Colors, paint_zone};
use crate::{animation::Zone, render::fill::blend_rect};
use wm_core::layout::Rect;

const W: i32 = 960;
const H: i32 = 540;

fn backdrop(frame: &mut [u8]) {
    for y in 0..H {
        for x in 0..W {
            // Dark editor on the left, light document on the right, a window card above.
            let [r, g, b] = if x < 480 {
                [30, 34, 44]
            } else {
                [236, 238, 242]
            };
            let at = (y * W + x) as usize * 4;
            frame[at..at + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }

    let card = Rect::new(380, 150, 200, 140);

    for y in card.y..card.y + card.h {
        for x in card.x..card.x + card.w {
            let at = (y * W + x) as usize * 4;
            frame[at..at + 4].copy_from_slice(&[150, 120, 90, 255]);
        }
    }
}

fn shot(dir: &std::path::Path, name: &str, zone: Zone) {
    let mut frame = vec![0u8; (W * H * 4) as usize];
    backdrop(&mut frame);
    let colors = Colors::of(&stilra_config::Theme::default());
    let _ = paint_zone::<()>(zone, colors, Rect::new(0, 0, W, H), |rect, color| {
        blend_rect(&mut frame, W as usize, rect, color);
        Ok(())
    });
    let mut out = format!("P6\n{W} {H}\n255\n").into_bytes();

    for pixel in frame.as_chunks::<4>().0 {
        out.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }

    std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
}

#[test]
fn write_design_frames() {
    let Some(dir) = std::env::var_os("TILE_PREVIEW_SHOTS") else {
        return;
    };

    for (scale, tag) in [(1.0_f32, "1.0"), (1.15, "1.15")] {
        let s = |v: i32| (v as f32 * scale).round() as i32;
        let radius = s(10);
        let a = Rect::new(s(20), s(20), s(400), s(500));
        let b = Rect::new(s(440), s(20), s(500), s(500));
        let dragged = Rect::new(s(380), s(150), s(200), s(140));
        let mix = |from: Rect, to: Rect, t: f32| {
            let m = |x: i32, y: i32| (x as f32 + (y - x) as f32 * t).round() as i32;
            Rect::new(
                m(from.x, to.x),
                m(from.y, to.y),
                m(from.w, to.w),
                m(from.h, to.h),
            )
        };

        let dir = std::path::Path::new(&dir).join(tag);
        std::fs::create_dir_all(&dir).unwrap();
        let zone = |rect, alpha| Zone {
            rect,
            alpha,
            radius,
        };

        shot(&dir, "1-appear-early", zone(mix(dragged, a, 0.35), 35));
        shot(&dir, "2-appear-mid", zone(mix(dragged, a, 0.7), 75));
        shot(&dir, "3-settled-left", zone(a, 100));
        shot(&dir, "4-zone-change-mid", zone(mix(a, b, 0.5), 100));
        shot(&dir, "5-settled-right", zone(b, 100));
    }
}
