#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::prelude::*;
use crate::vk::{Area, CapturePlanes, Device, test_hooks};
use crate::vk::{Canvas, QuadPipelines};
use std::rc::Rc;
use stilra_sys_vulkan_pipelines::shaders::{self, Color};
use stilra_sys_vulkan_resources::stepped::SteppedColor;
use stilra_sys_vulkan_resources::target::OutputTarget;

const TEXTURE: u32 = 7;
const LEFT: Area = area(0, 0, 40, 32);
/// Of another size than the left one, as monitors are.
const RIGHT: Area = area(40, 0, 24, 48);

const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

fn open(width: u32, height: u32) -> Option<Canvas> {
    let mut graphics = QuadPipelines::new(Rc::new(Device::open(0).ok()?)).unwrap();
    test_hooks::hook_pipelines(&mut graphics);
    let graphics = Rc::new(graphics);
    // SAFETY: the canvas is private to this function or test.
    Some(unsafe { Canvas::new(graphics, width, height) }.unwrap())
}

fn clip(first: Area, second: Area) -> Area {
    let left = first.x.max(second.x);
    let top = first.y.max(second.y);
    let right = (first.x + first.width as i32).min(second.x + second.width as i32);
    let bottom = (first.y + first.height as i32).min(second.y + second.height as i32);
    area(left, top, (right - left) as u32, (bottom - top) as u32)
}

/// A background, a texture and a translucent fill, both across the edge at x = 40.
/// Returns what the frame's capture and mirror held.
fn frame(canvas: &mut Canvas, shown: Area) -> (Vec<u8>, Vec<u8>) {
    let pixels: Vec<u8> = (0..16 * 16 * 4).map(|byte| (byte % 251) as u8).collect();
    let mut uploads = canvas.uploads().unwrap();

    if uploads.texture(TEXTURE, 16, 16, false).unwrap() {
        uploads
            .write(TEXTURE, area(0, 0, 16, 16), &pixels, &[])
            .unwrap();
    }

    uploads
        .capture_output(CapturePlanes::Scene, Some(shown), std::iter::once(shown))
        .unwrap();
    uploads
        .mirror_output(false, std::iter::once(shown))
        .unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(shown, [0.1, 0.4, 0.7, 1.]).unwrap();
    let image = area(32, 4, 16, 16);
    paint.blit(TEXTURE, image, clip(image, shown), 1.).unwrap();
    let glass = area(36, 10, 20, 20);
    paint.fill(clip(glass, shown), [0.3, 0., 0., 0.5]).unwrap();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();

    let (at, rows) = canvas.captured_output().unwrap().next().unwrap();
    assert_eq!((at.x, at.y, at.width), (shown.x, shown.y, shown.width));

    let mirror = &canvas.mirror().unwrap().unwrap()[..rows.len()];
    (rows.to_vec(), mirror.to_vec())
}

/// `part` of a desktop image `width` pixels wide.
fn crop(desktop: &[u8], width: usize, part: Area) -> Vec<u8> {
    (0..part.height as usize)
        .flat_map(|row| {
            let start = ((part.y as usize + row) * width + part.x as usize) * 4;
            desktop[start..start + part.width as usize * 4].to_vec()
        })
        .collect()
}

#[test]
fn two_monitors_show_the_pixels_of_one_desktop() {
    let Some(mut whole) = open(64, 48) else {
        return eprintln!("skipped: no Vulkan device");
    };
    frame(&mut whole, area(0, 0, 64, 48));
    let desktop = whole.dump().unwrap();

    let mut canvas = open(LEFT.width, LEFT.height).unwrap();
    let mut other = canvas.new_screen(RIGHT).unwrap();

    // Twice, so that each monitor's images and mappings are used again.
    for _ in 0..2 {
        for shown in [LEFT, RIGHT] {
            let expected = crop(&desktop, 64, shown);
            let (captured, mirrored) = frame(&mut canvas, shown);
            assert!(
                canvas.dump().unwrap() == expected,
                "frame at x = {}",
                shown.x
            );
            assert!(captured == expected, "capture at x = {}", shown.x);
            assert!(mirrored == expected, "mirror at x = {}", shown.x);
            canvas.swap_screen(&mut other);
        }
    }

    assert_eq!(canvas.texture_counts().0, 1, "one texture serves both");
    canvas.drop_screen(other).unwrap();
}

/// Blue noise repeats every 16 pixels, so a monitor that starts at such a pixel writes the
/// codes that a larger canvas has there.
const HDR_RIGHT: Area = area(48, 16, 16, 32);

fn color() -> Color {
    let weights = [0.2627, 0.678, 0.0593];

    Color {
        rows: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
        src: [203., 10000., 1., 0.],
        dst: [203., 1000., 1., 0.],
        src_y: weights,
        src_tf: 1 | shaders::OPAQUE,
        dst_y: weights,
        dst_tf: 1,
        tone: [0.; 4],
    }
}

/// An HDR frame with an image shown scaled across the edge at x = 48, and its codes.
fn hdr_frame(canvas: &mut Canvas, shown: Area, encoded: bool) -> Vec<u8> {
    let pixels: Vec<u8> = (0..16 * 16 * 4).map(|byte| (byte % 251) as u8).collect();
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(TEXTURE, 16, 16, false).unwrap();
    uploads
        .write(TEXTURE, area(0, 0, 16, 16), &pixels, &[])
        .unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(shown, [0.3, 0.5, 0.7, 1.]).unwrap();
    let mut light = if encoded {
        paint.light_encoded().unwrap()
    } else {
        paint.light().unwrap()
    };
    light.frame(shown, &color()).unwrap();
    let image = area(37, 14, 21, 23);
    light
        .texture(TEXTURE, image, clip(image, shown), &color().stepped(image))
        .unwrap();
    drop(
        light
            .submit([shown], None, (&color(), &[]), std::iter::empty())
            .unwrap(),
    );
    canvas.completed().unwrap();

    canvas.dump_codes().unwrap().unwrap()
}

#[test]
fn an_hdr_monitor_shows_the_codes_of_one_desktop() {
    for encoded in [false, true] {
        let Some(mut whole) = open(64, 48) else {
            return eprintln!("skipped: no Vulkan device");
        };
        let desktop = hdr_frame(&mut whole, area(0, 0, 64, 48), encoded);
        let mut canvas = open(LEFT.width, LEFT.height).unwrap();
        let mut other = canvas.new_screen(HDR_RIGHT).unwrap();
        canvas.swap_screen(&mut other);

        // The second frame draws onto the codes of the first.
        for _ in 0..2 {
            let codes = hdr_frame(&mut canvas, HDR_RIGHT, encoded);
            assert!(codes == crop(&desktop, 64, HDR_RIGHT), "{encoded}");
        }
    }
}

/// A frame through a correction that swaps red and blue, dimmed and with an overlay.
fn tuned_frame(canvas: &mut Canvas, shown: Area) -> Vec<u8> {
    let table: Vec<u8> = (0..=255u8)
        .flat_map(|code| [code, code, code, 255])
        .collect();
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(TEXTURE, 256, 1, false).unwrap();
    uploads
        .write(TEXTURE, area(0, 0, 256, 1), &table, &[])
        .unwrap();
    let transform = Color {
        rows: [[0., 0., 1., 0.], [0., 1., 0., 0.], [1., 0., 0., 0.]],
        ..color()
    };
    let glass = clip(area(36, 10, 20, 20), shown);
    let fence = uploads
        .tuned_output(
            (TEXTURE, &transform),
            [shown],
            |paint| {
                paint.overwrite(shown, [0.1, 0.4, 0.7, 1.])?;
                paint.fill(glass, [0.3, 0., 0., 0.5])
            },
            &[(shown, [0., 0., 0., 0.25])],
            std::iter::once((glass, [0., 0., 0.2, 0.5])),
        )
        .unwrap();
    drop(fence);
    canvas.completed().unwrap();

    canvas.dump().unwrap()
}

#[test]
fn a_tuned_monitor_shows_the_pixels_of_one_desktop() {
    let Some(mut whole) = open(64, 48) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let desktop = tuned_frame(&mut whole, area(0, 0, 64, 48));
    let mut canvas = open(LEFT.width, LEFT.height).unwrap();
    let mut other = canvas.new_screen(RIGHT).unwrap();

    for shown in [LEFT, RIGHT] {
        assert!(tuned_frame(&mut canvas, shown) == crop(&desktop, 64, shown));
        canvas.swap_screen(&mut other);
    }
}

#[test]
fn a_draw_outside_the_monitor_is_refused() {
    let Some(mut canvas) = open(LEFT.width, LEFT.height) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let mut other = canvas.new_screen(RIGHT).unwrap();
    canvas.swap_screen(&mut other);
    let mut paint = canvas.uploads().unwrap().paint().unwrap();

    assert!(paint.overwrite(LEFT, [0.; 4]).is_err());
    assert!(paint.fill(area(0, 0, 4, 4), [0.; 4]).is_err());
    assert!(paint.overwrite(RIGHT, [0.; 4]).is_ok());
}

/// The display can come back on another monitor while its scanout images exist.
#[test]
fn scanout_images_do_not_keep_the_size_of_the_last_monitor() {
    let Some(mut canvas) = open(LEFT.width, LEFT.height) else {
        return eprintln!("skipped: no Vulkan device");
    };

    // As `make_scanout` leaves them, without export, which the software renderer lacks.
    canvas.ensure_target().unwrap();
    let graphics = canvas.graphics.clone();
    let second = OutputTarget::new(graphics, LEFT.width, LEFT.height).unwrap();
    canvas.chain = vec![None, Some(second)];

    frame(&mut canvas, LEFT);
    assert!(!canvas.show(LEFT).unwrap(), "nothing changed");

    let taller = area(0, 0, 40, 48);
    assert!(canvas.show(taller).unwrap());
    assert_eq!(canvas.targets(), 0, "the old images are not shown again");
    let (captured, _) = frame(&mut canvas, taller);
    assert_eq!(captured.len(), 40 * 48 * 4);
}

#[test]
fn timed_out_screen_is_retained_until_completion() {
    let Some(mut canvas) = open(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let mut screen = canvas.new_screen(RIGHT).unwrap();
    let graphics = canvas.graphics.clone();
    drop(canvas.begin().unwrap().submit().unwrap());
    canvas.swap_screen(&mut screen);
    let before = Rc::strong_count(&graphics);
    test_hooks::fail_next_wait();
    assert!(canvas.drop_screen(screen).is_err());
    assert_eq!(Rc::strong_count(&graphics), before);
    canvas.reap_completed().unwrap();
    assert!(Rc::strong_count(&graphics) < before);
}
