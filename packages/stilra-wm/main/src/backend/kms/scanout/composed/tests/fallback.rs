use super::*;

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
    state.display_replaced(1, size, 60_000);
    let area = state.drawn_area();
    let model: PlaneModel = "default,tiled".parse().unwrap();

    for refuse_import in [true, false] {
        let Ok(core) = crate::gpu::Selection::Vulkan.open("headless", size) else {
            return eprintln!("skipped: no Vulkan device");
        };

        let mut gpu = crate::gpu::Renderer::new(core);
        let canvas = &mut gpu.core.canvas;
        if let Err(error) = canvas.make_scanout(stilra_sys_vulkan::vk::Format::XR24, None, 2) {
            return eprintln!("skipped: Vulkan scanout allocations unavailable: {error}");
        }

        canvas.select(1);
        // Keep the installed scanout chain past a device-side import failure or TEST_ONLY refusal.
        let images = [canvas.export(0).unwrap(), canvas.export(1).unwrap()];
        let spec = if refuse_import {
            "noimport=XR24".to_owned()
        } else {
            format!("reject=primary:XR24:{:#x}", images[1].modifier)
        };

        let mut refusing: FakeDevice = spec.parse().unwrap();
        let mut scanout = Scanout::new(device::fake_planes(&model), 7, &model);
        let planes = scanout.planes.clone();
        refusing.set_planes(&planes);
        if refuse_import {
            assert!(GpuTargets::new(&mut refusing, &images, *b"XR24").is_err());
            scanout.gpu.off = true;
        } else {
            scanout.gpu.targets = Some(GpuTargets::new(&mut refusing, &images, *b"XR24").unwrap());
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
        let canvas = &state.render.gpu.as_ref().unwrap().core.canvas;
        assert_eq!(canvas.targets(), 0);
    }
}
