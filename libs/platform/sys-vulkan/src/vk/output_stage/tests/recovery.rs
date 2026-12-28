use super::*;

#[test]
fn abandoned_hdr_capture_retries_the_entire_image() {
    use crate::vk::{CapturePlanes, Shown};
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(8, 8);
    let params = color();
    for fail in [true, false] {
        let mut uploads = canvas.uploads().unwrap();
        assert!(!uploads.has_capture_storage());
        let captured = uploads
            .capture_output(
                CapturePlanes::SceneAndPq,
                Some(full(1, 1)),
                std::iter::empty(),
            )
            .unwrap()
            .unwrap();
        assert_eq!((captured.width, captured.height), (8, 8));
        uploads.mirror_output(true, std::iter::empty()).unwrap();
        let mut paint = uploads.paint().unwrap();
        paint.overwrite(area, [0.25, 0.5, 0.75, 1.]).unwrap();
        let mut light = paint.light().unwrap();
        light.frame(area, &params).unwrap();
        let invalid = [Shown::Sprite {
            texture: 999,
            viewport: area,
            clip: area,
            veil: 0,
            over_codes: false,
        }];
        let result = light.submit(
            [area],
            None,
            (&params, if fail { &invalid } else { &[] }),
            std::iter::empty(),
        );
        if fail {
            assert!(result.is_err());
            let stage = canvas.hdr.as_ref().unwrap();
            assert!(!stage.written && !stage.lit);
            assert!(canvas.dump_codes().unwrap().is_none());
        } else {
            drop(result.unwrap());
            let expected = canvas.dump_codes().unwrap().unwrap();
            assert_eq!(canvas.captured_codes().unwrap().unwrap().1, expected);
            assert_eq!(canvas.mirror().unwrap().unwrap(), expected);
            let scene = canvas.dump().unwrap();
            assert_eq!(canvas.captured_output().unwrap().next().unwrap().1, scene);
        }
    }
}

#[test]
fn direct_frames_never_sample_a_cached_light() {
    use crate::vk::Shown;
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(8, 8);
    let params = color();
    for warm in [false, true] {
        if warm {
            run_hdr_frame(&mut canvas, false);
        }

        let mut uploads = canvas.uploads().unwrap();
        uploads.texture(1, 8, 8, true).unwrap();
        uploads.write(1, area, &[255; 256], &[]).unwrap();
        let light = uploads.paint().unwrap().light_encoded().unwrap();
        let sprite = Shown::Sprite {
            texture: 1,
            viewport: area,
            clip: area,
            veil: 0,
            over_codes: true,
        };
        assert!(
            light
                .submit([area], None, (&params, &[sprite]), std::iter::empty())
                .is_err()
        );
    }
}

#[test]
fn missing_cube_and_aliased_shadow_are_errors() {
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let params = color();
    let mut uploads = canvas.uploads().unwrap();
    uploads.shadow_target(1, 8, 8).unwrap();
    assert!(uploads.convert(1, 1, &params).is_err());
    assert!(uploads.color_cube(2, 1, &[[0.; 4]], true).is_err());
    for side in [2, 17] {
        uploads
            .color_cube(2, side, &vec![[0.; 4]; side.pow(3) as usize], true)
            .unwrap();
    }

    uploads.retain(|_| false);
    let light = uploads.paint().unwrap().light().unwrap();
    assert!(
        light
            .submit(
                [full(8, 8)],
                Some((2, &params)),
                (&params, &[]),
                std::iter::empty()
            )
            .is_err()
    );
}

#[test]
fn move_onto_abandoned_texture_survives_rewind() {
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, 8, 8, true).unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    canvas.uploads().unwrap().texture(2, 4, 4, true).unwrap();
    canvas.commit_reserve(2, full(4, 4)).unwrap().fill(42);
    assert!(canvas.commit_pending(2));
    assert!(canvas.move_texture(1, 2));
    assert!(!canvas.commit_pending(2));
    canvas.uploads().unwrap();
    assert!(canvas.has_texture(2));
}

#[test]
fn export_failure_still_commits_the_queued_frame() {
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    canvas.slot.fail_export = true;
    let mut paint = canvas.begin().unwrap();
    paint.overwrite(full(8, 8), [1., 0., 0., 1.]).unwrap();
    assert!(paint.submit().is_err());
    assert!(canvas.slot.queued());
    canvas.slot.fail_next_wait.set(true);
    assert_eq!(
        canvas.completed().unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );
    assert!(canvas.slot.queued());
    canvas.completed().unwrap();
    assert_eq!(&canvas.dump().unwrap()[..4], &[0, 0, 255, 255]);
}

#[test]
fn rejected_scanout_growth_keeps_the_chain_and_mirror_precedes_release() {
    use crate::vk::Format;
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };
    if canvas.device().modifier_fns.is_none() {
        return eprintln!("skipped: no DRM modifiers");
    }

    canvas.make_scanout(Format::XR30, Some(&[0]), 1).unwrap();
    assert!(canvas.dump_chain_codes(0).unwrap().is_none());
    assert!(canvas.grow_scanout(Format::AR24, Some(&[0])).is_err());
    assert_eq!(canvas.targets(), 1);
    let area = full(8, 8);
    let params = color();
    let mut uploads = canvas.uploads().unwrap();
    uploads.mirror_output(true, std::iter::empty()).unwrap();
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area, [1., 0., 0., 1.]).unwrap();
    let mut light = paint.light_encoded().unwrap();
    light.frame(area, &params).unwrap();

    sim_counters::image_events();
    drop(
        light
            .submit([area], None, (&params, &[]), std::iter::empty())
            .unwrap(),
    );
    let image = canvas.pq_chain[0].image;
    let events = sim_counters::image_events();
    let order: Vec<_> = events
        .into_iter()
        .filter(|(handle, event)| *handle == image && *event != "initialize")
        .map(|(_, event)| event)
        .collect();
    assert_eq!(order, ["download", "release"]);
    let expected = canvas.dump_chain_codes(0).unwrap().unwrap();
    assert_eq!(canvas.mirror().unwrap().unwrap(), expected);
}

#[test]
fn abandoned_pq_read_repeats_the_initial_transition() {
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let params = color();
    let area = full(8, 8);
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(1, 8, 8, true).unwrap();
    uploads.write(1, area, &[255; 256], &[]).unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    for submit in [false, true] {
        let mut uploads = canvas.uploads().unwrap();
        sim_counters::image_events();
        uploads.read_pq((1, 7), (8, 8), &params).unwrap();
        assert_eq!(
            sim_counters::image_events()
                .iter()
                .filter(|(_, event)| *event == "initialize")
                .count(),
            1
        );
        if submit {
            drop(uploads.paint().unwrap().submit().unwrap());
        }

        assert_eq!(canvas.take_pq(7).unwrap().is_some(), submit);
    }
}

#[test]
fn supported_device_setup_errors_fail_the_fixture() {
    if Device::open(0).is_err() {
        return eprintln!("skipped: no Vulkan device");
    }
    assert!(
        std::panic::catch_unwind(|| open_with(8, 8, |_| Err(Error::other("pipeline failure"))))
            .is_err()
    );
    assert!(std::panic::catch_unwind(|| open_canvas(0, 8)).is_err());
}

#[test]
fn abandoned_scene_is_discarded_before_an_ordinary_frame() {
    let Some(mut canvas) = open_canvas(8, 8) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let area = full(8, 8);
    {
        let mut scene = canvas.uploads().unwrap().scene().unwrap();
        scene.overwrite(area, [1., 0., 0., 1.]).unwrap();
    }

    assert!(!canvas.sdr.as_ref().unwrap().initialized);

    let uploads = canvas.uploads().unwrap();
    assert!(uploads.canvas.sdr.is_none());
    let mut paint = uploads.paint().unwrap();
    paint.overwrite(area, [0., 1., 0., 1.]).unwrap();
    drop(paint.submit().unwrap());
    assert!(canvas.sdr.is_none());

    let params = color();
    let mut scene = canvas.uploads().unwrap().scene().unwrap();
    assert!(!scene.canvas.sdr.as_ref().unwrap().initialized);
    scene.overwrite(area, [0., 0., 1., 1.]).unwrap();
    let mut light = scene.light().unwrap();
    light.frame(area, &params).unwrap();
    assert!(!light.paint.canvas.sdr.as_ref().unwrap().initialized);
    drop(
        light
            .submit([area], None, (&params, &[]), std::iter::empty())
            .unwrap(),
    );
    canvas.completed().unwrap();
    assert!(canvas.sdr.as_ref().unwrap().initialized);
}
