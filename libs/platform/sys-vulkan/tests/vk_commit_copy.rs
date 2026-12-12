//! Commit-time copies reach a texture without any CPU copy of the surface, and the
//! texture reads back the same pixels. Runs on lavapipe; skips without a Vulkan driver.
use std::rc::Rc;
use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

const WIDTH: u32 = 32;
const HEIGHT: u32 = 16;
const ID: u32 = 7;

fn full() -> Area {
    Area {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
    }
}

fn canvas() -> Option<Canvas> {
    let device = Rc::new(Device::open(0).ok()?);
    let graphics = QuadPipelines::new(device).ok()?;

    Canvas::new(Rc::new(graphics), 64, 48).ok()
}

fn submit(canvas: &mut Canvas, commit: bool) {
    let mut uploads = canvas.uploads().unwrap();

    if uploads.texture(ID, WIDTH, HEIGHT, true).unwrap() {
        let base = base_pixels();
        uploads.write(ID, full(), &base, &[]).unwrap();
    }

    if commit {
        assert!(
            uploads.apply_commits(ID).unwrap(),
            "pending commits applied"
        );
    }

    let paint = uploads.paint();
    drop(paint.submit().unwrap());
    canvas.completed().unwrap();
}

fn base_pixels() -> Vec<u8> {
    (0..WIDTH * HEIGHT * 4).map(|i| (i % 251) as u8).collect()
}

#[test]
fn commit_copy_reaches_texture_without_a_cpu_copy() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    submit(&mut canvas, false);

    let mut before = vec![0; (WIDTH * HEIGHT * 4) as usize];
    canvas.read_texture(ID, &mut before).unwrap();
    assert_eq!(
        before,
        base_pixels(),
        "readback returns the uploaded pixels"
    );

    // Two commits: the later one overwrites part of the earlier one.
    let first = Area {
        x: 2,
        y: 1,
        width: 10,
        height: 6,
    };

    let second = Area {
        x: 6,
        y: 3,
        width: 8,
        height: 4,
    };

    canvas.commit_reserve(ID, first).unwrap().fill(0x11);
    canvas.commit_reserve(ID, second).unwrap().fill(0x22);
    assert!(canvas.commit_pending(ID));

    let mut expected = base_pixels();

    for (area, byte) in [(first, 0x11), (second, 0x22)] {
        for y in area.y..area.y + area.height as i32 {
            let start = ((y as u32 * WIDTH + area.x as u32) * 4) as usize;
            expected[start..start + area.width as usize * 4].fill(byte);
        }
    }

    // A reader before the frame sees the commits too.
    let mut pending = vec![0; before.len()];
    canvas.read_texture(ID, &mut pending).unwrap();
    assert_eq!(
        pending, expected,
        "readback overlays commits not yet uploaded"
    );

    let size = expected.len();
    assert!(canvas.read_texture_pixels(ID, size - 4).is_err());
    assert!(canvas.read_texture_pixels(ID + 1, size).is_err());
    let mut owned = canvas.read_texture_pixels(ID, size).unwrap();
    assert_eq!(
        &owned[..],
        expected,
        "owned readback overlays both pending commits"
    );
    assert!(canvas.commit_pending(ID));
    owned[0] ^= 0xff;

    submit(&mut canvas, true);
    assert!(!canvas.commit_pending(ID));

    let mut after = vec![0; before.len()];
    canvas.read_texture(ID, &mut after).unwrap();
    assert_eq!(after, expected, "the frame uploaded the commits");
    drop(canvas);
    assert_eq!(owned[0], expected[0] ^ 0xff);
    assert_eq!(&owned[1..], &expected[1..], "pixels outlive the renderer");
    owned
        .resize(size / 2)
        .expect("no lingering destination pin");
}

#[test]
fn a_commit_covered_by_a_later_one_is_dropped() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    submit(&mut canvas, false);
    canvas.commit_reserve(ID, full()).unwrap().fill(1);
    let used = canvas.memory().uploads;
    canvas.commit_reserve(ID, full()).unwrap().fill(2);

    assert_eq!(
        canvas.memory().uploads,
        used,
        "the covered buffer is reused"
    );
}

#[test]
fn replacing_a_covered_copy_keeps_the_newest_pixels_last() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);
    let left = Area {
        width: 20,
        ..full()
    };
    let right = Area {
        x: 12,
        width: 20,
        ..full()
    };
    canvas.commit_reserve(ID, left).unwrap().fill(1);
    canvas.commit_reserve(ID, right).unwrap().fill(2);
    let used = canvas.memory().uploads;
    canvas.commit_reserve(ID, left).unwrap().fill(3);
    assert_eq!(canvas.memory().uploads, used);
    assert_eq!(canvas.commit_extent(ID).0, 2);

    submit(&mut canvas, true);
    let mut after = base_pixels();
    canvas.read_texture(ID, &mut after).unwrap();
    for row in after.as_chunks::<{ WIDTH as usize * 4 }>().0 {
        assert_eq!(&row[..80], &[3; 80]);
        assert_eq!(&row[80..], &[2; 48]);
    }
}

#[test]
fn readback_requires_a_submitted_texture() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let pixels = base_pixels();
    {
        let mut uploads = canvas.uploads().unwrap();
        assert!(uploads.texture(ID, WIDTH, HEIGHT, true).unwrap());
        uploads.write(ID, full(), &pixels, &[]).unwrap();
    }
    let mut out = vec![0; pixels.len()];
    assert!(canvas.read_texture_pixels(ID, pixels.len()).is_err());
    assert!(canvas.read_texture(ID, &mut out).is_err());
    assert!(out.iter().all(|byte| *byte == 0));

    submit(&mut canvas, false);
    assert_eq!(
        &canvas.read_texture_pixels(ID, pixels.len()).unwrap()[..],
        pixels
    );
    canvas.read_texture(ID, &mut out).unwrap();
    assert_eq!(out, pixels);
}
