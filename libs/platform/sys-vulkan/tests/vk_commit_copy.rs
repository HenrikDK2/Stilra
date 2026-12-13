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
fn staged_rows_preserve_stride_offsets_and_solid_overrides() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };

    let mut expected = base_pixels();
    let changed = vec![63; expected.len()];
    let row = WIDTH as usize * 4;
    let stride = row + 12;
    let pitched = vec![99; (HEIGHT as usize - 1) * stride + row];
    let color = [9, 8, 7, 6];
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(ID, WIDTH, HEIGHT, true).unwrap();
    uploads.write(ID, full(), &expected, &[]).unwrap();
    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();

    let mut uploads = canvas.uploads().unwrap();
    let packed = Area {
        y: 1,
        height: 2,
        ..full()
    };
    uploads.write(ID, packed, &changed, &[Some(color)]).unwrap();
    expected[row..3 * row].fill(63);

    let mixed = Area {
        y: 4,
        height: 3,
        ..full()
    };
    let mut solids = vec![None; 6];
    solids[5] = Some(color);
    uploads.write(ID, mixed, &changed, &solids).unwrap();
    expected[4 * row..7 * row].fill(63);
    expected[5 * row..6 * row]
        .as_chunks_mut::<4>()
        .0
        .fill(color);

    let partial = Area {
        x: 3,
        y: 15,
        width: 7,
        height: 1,
    };
    uploads
        .write_strided(ID, partial, &pitched, Some(stride), &[])
        .unwrap();
    expected[15 * row + 12..15 * row + 40].fill(99);

    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();
    let mut actual = vec![0; expected.len()];
    canvas.read_texture(ID, &mut actual).unwrap();
    assert_eq!(actual, expected);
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
fn clipped_and_fragmented_staged_uploads_keep_exact_pixels() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);

    let first = Area {
        x: 2,
        y: 1,
        width: 20,
        height: 12,
    };
    let second = Area {
        x: 6,
        y: 1,
        width: 12,
        height: 9,
    };
    let separate = Area {
        x: 24,
        y: 3,
        width: 5,
        height: 7,
    };
    let fragments: Vec<_> = (0..8)
        .map(|column| Area {
            x: 2 * column + 1,
            width: 1,
            ..full()
        })
        .chain((0..4).map(|row| Area {
            y: 2 * row + 1,
            height: 1,
            ..full()
        }))
        .collect();
    let mut expected = base_pixels();
    let mut actual = vec![0; expected.len()];

    for areas in [
        vec![first, separate, second],
        std::iter::once(full()).chain(fragments).collect(),
        vec![first, separate],
    ] {
        for (i, area) in areas.into_iter().enumerate() {
            let rows = canvas.commit_reserve(ID, area).unwrap();
            for (j, byte) in rows.iter_mut().enumerate() {
                *byte = ((j * 7 + i * 19) % 251) as u8;
            }
            let stride = area.width as usize * 4;
            for (row, pixels) in rows.chunks_exact(stride).enumerate() {
                let offset = ((area.y as usize + row) * WIDTH as usize + area.x as usize) * 4;
                expected[offset..offset + stride].copy_from_slice(pixels);
            }
        }

        canvas.read_texture(ID, &mut actual).unwrap();
        assert_eq!(actual, expected, "pending commit overlay");
        let mut uploads = canvas.uploads().unwrap();
        assert!(uploads.apply_commits(ID).unwrap());
        drop(uploads.paint().submit().unwrap());
        canvas.completed().unwrap();
        canvas.read_texture(ID, &mut actual).unwrap();
        assert_eq!(actual, expected, "submitted commit pixels");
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

#[test]
fn timed_readback_preserves_pending_pixels_and_job_measurement() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);
    let bytes = (WIDTH * HEIGHT * 4) as usize;
    let (missing, empty) = canvas.timed_texture_pixels(ID + 1, bytes);
    assert!(missing.is_err());
    assert!(empty.previous.is_none() && empty.queue.is_none() && empty.fence.is_none());

    for jobs in [false, true, false] {
        canvas.profile_gpu_jobs(jobs);
        canvas.commit_reserve(ID, full()).unwrap().fill(42);
        let (result, timing) = canvas.timed_texture_pixels(ID, bytes);
        assert_eq!(&result.unwrap()[..], vec![42; bytes]);
        assert!(canvas.commit_pending(ID));
        assert_eq!(canvas.gpu_submit_timing().is_some(), jobs);
        let staged = timing.staging.is_some();
        assert_eq!(timing.copy.is_some(), staged);
        eprintln!("staged={staged}, persistent jobs={jobs}");
        let mut last = 0;
        for stage in [
            timing.previous,
            timing.allocation,
            timing.import,
            timing.staging,
            timing.record,
            timing.queue,
            timing.export,
            timing.fence,
            timing.copy,
            timing.overlay,
        ]
        .into_iter()
        .enumerate()
        .filter(|(index, _)| staged || !matches!(index, 3 | 8))
        {
            let time = stage.1.expect("missing readback stage");
            assert!(time.start >= last && time.end >= time.start);
            last = time.end;
        }
    }
}

#[test]
fn unused_textures_release_on_removal_and_resize() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let removed = ID + 1;
    let resized = ID + 2;
    let mut uploads = canvas.uploads().unwrap();
    for id in [ID, removed, resized] {
        assert!(uploads.texture(id, WIDTH, HEIGHT, true).unwrap());
        uploads.write(id, full(), &base_pixels(), &[]).unwrap();
    }
    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();
    canvas.commit_reserve(ID, full()).unwrap().fill(42);

    let mut uploads = canvas.uploads().unwrap();
    uploads.retain(|id| id != removed);
    let half = Area {
        width: WIDTH / 2,
        ..full()
    };
    assert!(
        uploads
            .texture(resized, half.width, half.height, true)
            .unwrap()
    );
    let replacement = vec![117; (half.width * half.height * 4) as usize];
    uploads.write(resized, half, &replacement, &[]).unwrap();
    assert!(uploads.apply_commits(ID).unwrap());
    drop(uploads.paint().submit().unwrap());

    assert_eq!(canvas.texture_counts(), (2, 0));
    assert_eq!(canvas.memory().retired_textures, 0);
    let mut after = vec![0; replacement.len()];
    canvas.read_texture(resized, &mut after).unwrap();
    assert_eq!(after, replacement);
    let mut committed = base_pixels();
    canvas.read_texture(ID, &mut committed).unwrap();
    assert!(committed.iter().all(|&byte| byte == 42));
}

#[test]
fn same_frame_draw_keeps_replaced_texture_alive() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let red = [0, 0, 255, 255].repeat((WIDTH * HEIGHT) as usize);
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.texture(ID, WIDTH, HEIGHT, true).unwrap());
    uploads.write(ID, full(), &red, &[]).unwrap();
    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();

    let mut uploads = canvas.uploads().unwrap();
    let mut layer = uploads.layer(full()).unwrap();
    layer.blit(ID, full(), full(), 1.).unwrap();
    let image = layer.finish();
    uploads.retain(|_| false);
    assert!(uploads.texture(ID, WIDTH, HEIGHT, true).unwrap());
    let blue = [255, 0, 0, 255].repeat((WIDTH * HEIGHT) as usize);
    uploads.write(ID, full(), &blue, &[]).unwrap();
    let mut paint = uploads.paint();
    paint.layer_image(&image, full(), 1.).unwrap();
    drop(paint.submit().unwrap());

    assert_eq!(canvas.texture_counts(), (1, 1));
    canvas.completed().unwrap();
    assert_eq!(
        &canvas.dump().unwrap()[..WIDTH as usize * 4],
        &red[..WIDTH as usize * 4]
    );
    let mut after = vec![0; blue.len()];
    canvas.read_texture(ID, &mut after).unwrap();
    assert_eq!(after, blue);
    canvas.reap_completed().unwrap();
    assert_eq!(canvas.texture_counts(), (1, 0));
}

#[test]
fn replacing_a_host_import_releases_only_completed_copies() {
    use stilra_sys::memory::PixelMemory;

    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let bytes = (WIDTH * HEIGHT * 4) as usize;
    let stride = WIDTH as usize * 4;
    let mut previous = PixelMemory::new(bytes);
    previous.fill(7);
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(ID, WIDTH, HEIGHT, true).unwrap();
    if !uploads
        .write_pinned(ID, full(), &previous.pin().unwrap(), 0, stride)
        .unwrap()
    {
        eprintln!("skipped: no Vulkan host-pointer import");
        return;
    }
    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();

    let mut left = PixelMemory::new(bytes);
    let mut right = PixelMemory::new(bytes);
    left.fill(31);
    right.fill(73);
    let half = Area {
        width: WIDTH / 2,
        ..full()
    };
    let mut uploads = canvas.uploads().unwrap();
    assert!(
        uploads
            .write_pinned(ID, half, &left.pin().unwrap(), 0, stride)
            .unwrap()
    );
    previous.resize(bytes * 2).expect("old import was released");
    assert!(
        uploads
            .write_pinned(
                ID,
                Area {
                    x: WIDTH as i32 / 2,
                    ..half
                },
                &right.pin().unwrap(),
                0,
                stride,
            )
            .unwrap()
    );
    assert!(
        left.resize(bytes * 2).is_err(),
        "recorded copy still owns the import"
    );
    drop(uploads.paint().submit().unwrap());
    canvas.completed().unwrap();
    canvas.reap_completed().unwrap();
    left.resize(bytes * 2)
        .expect("completed copy released the import");

    let mut after = vec![0; bytes];
    canvas.read_texture(ID, &mut after).unwrap();
    for row in after.chunks_exact(stride) {
        assert_eq!(&row[..stride / 2], &[31; WIDTH as usize * 2]);
        assert_eq!(&row[stride / 2..], &[73; WIDTH as usize * 2]);
    }
}
