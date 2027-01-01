use super::*;
use crate::backend::kms::Pixels;
use crate::output::output_scale::mixed_hdr;
use crate::output::output_size::display_replaced;
use crate::output::outputs::add_outputs;
use crate::render::gpu::dumb::GpuDumbState;
use crate::render::gpu::kms::GpuKmsState;
use crate::render::gpu::targets::GpuTargetState;
use crate::render::output_color;
use crate::scanout::KmsScanoutState;
use stilra_sys_vulkan::vk::Format as VkFormat;

#[stilra_unit::test]
fn dumb_primary_clears_the_offsets_of_the_previous_cropped_buffer() {
    let model: PlaneModel = "default".parse().unwrap();
    let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
    let plane = scanout.plane(Slot::Primary).unwrap();
    let mut committed = Vec::new();
    request::push_plane(
        &mut committed,
        &plane,
        7,
        Some(&Shown {
            fb: 17,
            source: Rect::new(13, 9, 60, 30),
            destination: Rect::new(0, 0, 60, 30),
            fence: None,
        }),
    );
    scanout.push_composed(&plane);
    committed.extend_from_slice(scanout.request());

    for axis in [Prop::SrcX, Prop::SrcY] {
        assert_eq!(
            committed
                .iter()
                .rfind(|entry| entry.prop == axis)
                .unwrap()
                .value,
            0
        );
    }
}

#[stilra_unit::test]
fn abandoned_gpu_chain_is_replaced_before_the_dumb_mirror_draws() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let size = (64, 32);
    display_replaced(&mut state, 1, size, 60_000);
    start_hdr(&mut state);
    let area = state.drawn_area();
    let model: PlaneModel = "default,tiled".parse().unwrap();

    for refuse_import in [true, false] {
        let Some(mut gpu) = pq_scanout(size) else {
            return;
        };

        let canvas = &mut gpu.core.canvas;
        canvas.select(1);
        // Keep the installed scanout chain past a device-side import failure or TEST_ONLY refusal.
        let images = [canvas.export(0).unwrap(), canvas.export(1).unwrap()];
        let spec = if refuse_import {
            "noimport=XR30".to_owned()
        } else {
            format!("reject=primary:XR30:{:#x}", images[1].modifier)
        };

        let mut refusing: FakeDevice = spec.parse().unwrap();
        let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
        let planes = scanout.planes.clone();
        refusing.set_planes(&planes);
        if refuse_import {
            assert!(GpuTargets::new(&mut refusing, &images, *b"XR30").is_err());
            scanout.gpu.off = true;
        } else {
            scanout.gpu.targets = Some(GpuTargets::new(&mut refusing, &images, *b"XR30").unwrap());
            scanout.gpu.frame = Some(1);
        }

        state.direct.scanout = Some(scanout);
        state.scan_out(&mut refusing, None);
        assert!(!state.owns_gpu_chain(), "{spec}");
        assert!(canvas.targets() > 0);

        state.render.gpu = Some(gpu);
        state.dirty.clear();
        state.dirty.add(Rect::new(area.x, area.y, 1, 1));
        let mirrored = state.gpu_compose_dumb(false).unwrap();
        assert!(mirrored.iter().any(|rect| rect.clip(area) == area));
        let canvas = &mut state.render.gpu.as_mut().unwrap().core.canvas;
        assert_eq!(canvas.targets(), 0);
        assert!(canvas.dump_codes().unwrap().is_some());
    }
}

#[stilra_unit::test]
fn mixed_hdr_with_a_software_cursor_retires_the_displayed_pq_chain() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    add_outputs(&mut state, 1);
    state.outputs[1].set_native_size((64, 32));
    display_replaced(&mut state, 1, (64, 32), 60_000);
    state.hdr.per_output = Some(true);
    state.outputs[0].hdr = true;
    start_hdr(&mut state);
    assert!(mixed_hdr(&state) && state.render.sdr_output.is_some());
    let size = (state.w, state.h);
    let Some(mut gpu) = pq_scanout(size) else {
        return;
    };

    let model: PlaneModel = "default,tiled".parse().unwrap();
    let mut device = RecordingDevice::new();
    let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
    device.inner.set_planes(&scanout.planes);
    let canvas = &mut gpu.core.canvas;
    let images = [canvas.export(0).unwrap(), canvas.export(1).unwrap()];
    let mut targets = GpuTargets::new(&mut device, &images, *b"XR30").unwrap();
    let framebuffers: Vec<_> = targets.fbs().collect();

    let shown = targets.acquire().unwrap();
    canvas.select(shown);
    targets.rendered(shown);
    scanout.gpu.frame = Some(shown);
    scanout.gpu.targets = Some(targets);
    scanout.gpu.hdr = true;
    scanout.committed();
    scanout.flipped(&mut device);
    state.direct.scanout = Some(scanout);
    state.render.gpu = Some(gpu);

    assert_eq!(
        state.kms_compose(&mut device, None, true, &mut Vec::new()),
        (false, false)
    );
    assert!(state.owns_gpu_chain(), "KMS still owns the displayed chain");
    assert!(!state.gpu_compose_dumb(true).unwrap().is_empty());
    let scanout = state.direct.scanout.as_mut().unwrap();
    assert!(!scanout.gpu.off);
    assert!(scanout.gpu.targets.is_none());
    assert_eq!(scanout.gpu.retired, framebuffers);
    assert!(device.removed.is_empty());
    let canvas = &mut state.render.gpu.as_mut().unwrap().core.canvas;
    assert_eq!(canvas.targets(), 0, "the mirror used a private target");
    assert!(canvas.dump_codes().unwrap().is_some());

    scanout.flipped(&mut device);
    assert_eq!(device.removed, framebuffers);
}

fn start_hdr(state: &mut State) {
    let config = wm_core::config::Config::parse(
        "output {\n brightness = 60\n}\n",
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    let settings = output_color::Settings::reloaded(&config, None, None);
    output_color::start_with_target(state, settings, Pixels::Pending);
}

fn pq_scanout(size: (i32, i32)) -> Option<crate::gpu::Renderer> {
    let mut gpu = crate::gpu::test_vulkan::renderer(size)?;
    let format = VkFormat::XR30;
    let modifiers = gpu.core.device().modifiers(format).unwrap();
    if !modifiers.iter().any(|modifier| modifier.exportable) {
        eprintln!("skipped: Vulkan has no exportable XR30 color attachment");
        return None;
    }

    gpu.core.canvas.make_scanout(format, None, 2).unwrap();
    Some(gpu)
}
