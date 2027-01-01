use super::*;
use crate::render::gpu::dumb::GpuDumbState;
use crate::{
    output::output_scale::{mixed_hdr, reapply_hdr},
    render::{night_light::night_temperature, views::frame::ViewsFrameState as _},
};
use std::{fs::File, io::Write, os::fd::AsRawFd};

/// A sampled relative-intent display profile with a nonlinear device response.
fn profile(strength: u8) -> File {
    let mut tag = vec![0; 48];
    tag[..4].copy_from_slice(b"mft1");
    tag[8..11].copy_from_slice(&[3, 3, 2]);
    for offset in [12, 28, 44] {
        tag[offset..offset + 4].copy_from_slice(&65536u32.to_be_bytes());
    }

    for _ in 0..3 {
        tag.extend(0..=255);
    }

    for index in 0..24 {
        tag.push(if index % 6 < 3 {
            strength / 3
        } else {
            strength
        });
    }

    for _ in 0..3 {
        tag.extend((0..=255u32).map(|value| (value * value / 255) as u8));
    }

    let mut bytes = vec![0; 144];
    bytes[16..24].copy_from_slice(b"RGB XYZ ");
    bytes[36..40].copy_from_slice(b"acsp");
    bytes[128..132].copy_from_slice(&1u32.to_be_bytes());
    bytes[132..136].copy_from_slice(b"B2A1");
    bytes[136..140].copy_from_slice(&144u32.to_be_bytes());
    bytes[140..144].copy_from_slice(&(tag.len() as u32).to_be_bytes());
    bytes.extend(tag);
    let mut file = stilra_sys::memory::anonymous_file().unwrap();
    file.write_all(&bytes).unwrap();
    file
}

fn calibrated(file: &File) -> crate::render::output_color::Settings {
    let mut settings = plain_settings();
    settings.tuning.icc = Some(format!("/proc/self/fd/{}", file.as_raw_fd()));
    settings
}

#[stilra_unit::test]
fn mixed_hdr_codes_use_the_same_profile_grid_as_an_hdr_only_output() {
    let (Some(mut pure), Some(mut mixed)) = (desktop(), desktop()) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let file = profile(220);
    let settings = calibrated(&file);
    start_with_target(&mut pure.state, settings.clone(), Pixels::Pending);
    mixed.state.hdr.per_output = Some(true);
    let left = mixed.state.outputs[0].name.clone();
    mixed
        .state
        .hdr
        .overrides
        .push((left, wm_core::config::HdrMode::Off));
    reapply_hdr(&mut mixed.state, &settings);
    assert!(mixed_hdr(&mixed.state));

    let sdr = mixed.state.render.sdr_output.as_ref().unwrap();
    let hdr = mixed.state.render.output_color.as_ref().unwrap();
    let (_, sdr_texels) = sdr.icc_grid().unwrap().texels();
    let (_, hdr_texels) = hdr.icc_grid().unwrap().texels();
    assert!(
        sdr_texels != hdr_texels,
        "fixture needs distinct SDR and PQ grids"
    );

    draw(&mut pure.state);
    draw(&mut mixed.state);
    let width = mixed.state.w as usize;
    let right = mixed.state.outputs[1].canvas;
    // Compare outside the blurred overlay (`across` ends at x = LEFT.0 + 30) where both
    // legacy icc.frag (mixed) and unified icc_hdr.frag (pure) sample the same HDR grid.
    let unblurred = Rect::new(right.x + 32, right.y, right.w - 32, right.h);
    let mixed_codes = crop(&pq(&mut mixed.state), width, unblurred);
    let pure_codes = crop(&pq(&mut pure.state), width, unblurred);
    for (m, p) in mixed_codes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(pure_codes.as_chunks::<4>().0.iter())
    {
        let (mw, pw) = (u32::from_le_bytes(*m), u32::from_le_bytes(*p));
        for shift in [0, 10, 20] {
            let mc = (mw >> shift) & 1023;
            let pc = (pw >> shift) & 1023;
            assert!(
                mc.abs_diff(pc) <= 2,
                "mixed vs pure HDR ICC code mismatch: {mc} vs {pc}"
            );
        }
    }
}

#[stilra_unit::test]
fn switching_views_restores_the_cube_for_each_monitors_profile() {
    let Some(mut scene) = desktop() else {
        return eprintln!("skipped: no Vulkan device");
    };

    let first = profile(220);
    let second = profile(110);
    let state = &mut scene.state;
    let ids = [state.outputs[0].id, state.outputs[1].id];
    state.split_views(&ids);
    let render = |state: &mut State, id| {
        state
            .draw_view(id, |state| {
                state.dirty.add(state.drawn_area());
                state.gpu_compose_dumb(false).unwrap();
                pq(state)
            })
            .unwrap()
    };
    state.in_view(ids[0], |state| {
        start_with_target(state, calibrated(&first), Pixels::Pending);
    });

    let left = render(state, ids[0]);
    state.in_view(ids[1], |state| {
        start_with_target(state, calibrated(&second), Pixels::Pending);
    });
    let right = render(state, ids[1]);
    assert_ne!(&left[..4], &right[..4]);
    assert!(render(state, ids[0]) == left);
    assert!(render(state, ids[1]) == right);
}

#[stilra_unit::test]
fn leaving_hdr_applies_the_same_sdr_tuning_as_mixed_startup() {
    let (Some(mut startup), Some(mut switched)) = (desktop(), desktop()) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let mut settings = plain_settings();
    settings.tuning.brightness = 60;
    let source = "output {\n night-temperature = 3400\n}\n";
    let config = wm_core::config::Config::parse(source, wm_core::keymap::Mods::SUPER).unwrap();
    settings.tuning.night = config.color.night;
    assert_eq!(settings.tuning.night.as_ref().unwrap().kelvin, 3400);
    for state in [&mut startup.state, &mut switched.state] {
        state.hdr.per_output = Some(true);
    }

    reapply_hdr(&mut switched.state, &settings);
    assert!(switched.state.render.sdr_output.is_none());
    draw(&mut switched.state);

    for state in [&mut startup.state, &mut switched.state] {
        let name = state.outputs[0].name.clone();
        state
            .hdr
            .overrides
            .push((name, wm_core::config::HdrMode::Off));
        reapply_hdr(state, &settings);
        assert!(
            state.render.sdr_output.is_some(),
            "SDR stage on mixed desktop"
        );
        assert_eq!(night_temperature(state), Some(3400.));
    }

    let compare = |state: &mut State| {
        let sdr = draw(state).swap_remove(0);
        let width = state.w as usize;
        let hdr = state.outputs[1].canvas;
        (sdr, crop(&pq(state), width, hdr))
    };
    let expected = compare(&mut startup.state);
    let actual = compare(&mut switched.state);
    assert!(
        actual.0 == expected.0,
        "SDR monitor differs after switching"
    );
    assert!(
        actual.1 == expected.1,
        "HDR monitor differs after switching"
    );
}
