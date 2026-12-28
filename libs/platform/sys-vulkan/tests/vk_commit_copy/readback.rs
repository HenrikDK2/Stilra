use super::*;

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

    drop(uploads.paint().unwrap().submit().unwrap());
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
    drop(uploads.paint().unwrap().submit().unwrap());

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
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();

    let mut uploads = canvas.uploads().unwrap();
    let mut layer = uploads.layer(full()).unwrap();
    layer.blit(ID, full(), full(), 1.).unwrap();
    let image = layer.finish();
    uploads.retain(|_| false);
    assert!(uploads.texture(ID, WIDTH, HEIGHT, true).unwrap());
    let blue = [255, 0, 0, 255].repeat((WIDTH * HEIGHT) as usize);
    uploads.write(ID, full(), &blue, &[]).unwrap();
    let mut paint = uploads.paint().unwrap();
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

    drop(uploads.paint().unwrap().submit().unwrap());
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
    drop(uploads.paint().unwrap().submit().unwrap());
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

#[test]
fn downscaled_commits_use_source_bounds_and_upload_through_the_source() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let spec = stilra_sys_vulkan::vk::Downscale {
        buffer: (WIDTH, HEIGHT),
        physical: (WIDTH / 2, HEIGHT / 2),
        alpha: true,
        window: None,
    };
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .downscale(ID, spec, |u| u.write(ID, full(), &base_pixels(), &[]))
        .unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();

    let edge = Area {
        x: WIDTH as i32 - 4,
        y: HEIGHT as i32 - 4,
        width: 4,
        height: 4,
    };
    for outside in [Area { x: 1, ..full() }, Area { y: 1, ..full() }] {
        assert!(canvas.commit_reserve(ID, outside).is_err());
    }
    for (area, value) in [(full(), 42), (edge, 85)] {
        canvas.commit_reserve(ID, area).unwrap().fill(value);
        if value == 42 {
            // Bilinear sampling straddles the boundary of these two commits.
            let odd = Area {
                x: 27,
                y: 11,
                width: 5,
                height: 5,
            };
            canvas.commit_reserve(ID, odd).unwrap().fill(86);
        }
        let mut pixels = vec![0; (spec.physical.0 * spec.physical.1 * 4) as usize];
        canvas.read_texture(ID, &mut pixels).unwrap();
        assert_eq!(pixels[0], 42);
        assert_eq!(pixels.last(), Some(&if value == 42 { 86 } else { value }));
        assert_eq!(pixels[(6 * 16 + 13) * 4], 64);
        let mut uploads = canvas.uploads().unwrap();
        uploads
            .downscale(ID, spec, |u| {
                assert!(u.apply_commits(ID)?);
                Ok(())
            })
            .unwrap();
        drop(uploads.paint().unwrap().submit().unwrap());
        canvas.completed().unwrap();
        let mut actual = vec![0; pixels.len()];
        canvas.read_texture(ID, &mut actual).unwrap();
        assert_eq!(actual, pixels);
    }

    // Staging is buffer-sized, but the physical target cannot take a direct copy.
    canvas.commit_reserve(ID, full()).unwrap().fill(21);
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.apply_commits(ID).is_err());
    uploads
        .downscale(ID, spec, |u| {
            assert!(u.apply_commits(ID)?);
            Ok(())
        })
        .unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    assert!(!canvas.commit_pending(ID));
}
