use super::*;
use crate::render::output_color;

#[stilra_unit::test]
fn prepare_shadows_notifies_external_gpu_when_state_gpu_is_none() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    attach_output_stream(&display, &mut state, XRGB8888);
    state.surfaces[1]
        .image
        .hdr
        .as_ref()
        .unwrap()
        .shadow
        .set(true);
    let id = state.surfaces[1].id;
    assert!(state.render.gpu.is_none());

    let mut damaged = Vec::new();
    prepare_shadows_with(&mut state, false, |state_gpu, surface| {
        assert!(state_gpu.is_none());
        damaged.push(surface.id);
    });
    assert_eq!(damaged, [id]);

    // Unchanged shadow does not trigger redundant upload damage.
    damaged.clear();
    prepare_shadows_with(&mut state, false, |_, surface| damaged.push(surface.id));
    assert!(damaged.is_empty());

    // Reference-white change invalidates shadow and triggers upload damage.
    state.set_reference_white(604);
    prepare_shadows_with(&mut state, false, |_, surface| damaged.push(surface.id));
    assert_eq!(damaged, [id]);

    // Stopping HDR invalidates again and triggers upload damage.
    damaged.clear();
    assert!(output_color::stop(&mut state).is_some());
    prepare_shadows_with(&mut state, false, |_, surface| damaged.push(surface.id));
    assert_eq!(damaged, [id]);
}

#[stilra_unit::test]
fn plan_marks_gpu_upload_damage_when_renderer_is_taken_from_state() {
    let (display, mut state, _client) = hdr_state();
    let Some(mut gpu) = crate::gpu::test_vulkan::renderer((state.w, state.h)) else {
        return eprintln!("skipped: no Vulkan device");
    };

    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    state.dirty.add(rect);

    // Mirror Vulkan compose: `state.render.gpu` is `None` while the caller owns `gpu`.
    assert!(state.render.gpu.is_none());
    plan(&mut state, Some(&mut gpu));
    let id = state.surfaces[1].id;
    let first = gpu.core.damage.remove(&id);
    assert!(
        first.is_some_and(|(size, damage)| size == (8, 8) && !damage.is_empty()),
        "initial remirror must mark full GPU upload damage"
    );

    // Changing reference white while `state.render.gpu` is attached invalidates the shadow;
    // the subsequent Vulkan compose takes `gpu` and passes `Some(&mut gpu)` to `plan`.
    state.render.gpu = Some(gpu);
    state.set_reference_white(604);
    let mut gpu = state.render.gpu.take().unwrap();
    assert!(state.render.gpu.is_none());
    assert!(gpu.core.damage.get(&id).is_none());

    plan(&mut state, Some(&mut gpu));
    let uploaded = gpu.core.damage.get(&id);
    assert!(
        uploaded.is_some_and(|(size, damage)| *size == (8, 8)
            && damage.iter().collect::<Vec<_>>() == [Rect::new(0, 0, 8, 8)]),
        "remirror during taken-renderer compose must schedule full GPU texture upload"
    );
}

#[stilra_unit::test]
fn white_change_clears_blur_caches_and_remirror_propagates_to_filtered_overlay() {
    let (display, mut state, _client) = hdr_state();
    let Some(gpu) = crate::gpu::test_vulkan::renderer((state.w, state.h)) else {
        return eprintln!("skipped: no Vulkan device");
    };

    state.render.gpu = Some(gpu);
    state.render.effects_enabled = true;

    let rect = Rect::new(0, 0, 16, 16);
    setup_hdr_surface(&mut state, 1, rect, false);
    attach_output_stream(&display, &mut state, XRGB8888);

    // Place a frosted translucent overlay on surface 0 above the HDR surface.
    let overlay = &mut state.surfaces[0];
    overlay.mapped = true;
    overlay.rect = Some(rect);
    overlay.decoration.border = false;
    overlay.image.w = rect.w;
    overlay.image.h = rect.h;
    overlay.image.alpha = true;
    overlay.image.pixels = PixelStorage::new((rect.w * rect.h * 4) as usize);
    overlay
        .image
        .pixels
        .as_chunks_mut::<4>()
        .0
        .fill([0, 0, 0, 80]);
    overlay.material.effects.blur = 4;
    overlay.material.effects.frost = 1;
    overlay.order.layer = 1;
    state.dirty.add(rect);

    // First compose populates the GPU blur cache and draws the 203-nit HDR backdrop.
    assert!(state.gpu_compose_dumb(false).is_some());
    let before = state
        .render
        .gpu
        .as_mut()
        .unwrap()
        .core
        .canvas
        .dump_codes()
        .unwrap()
        .expect("HDR codes");

    // Raising reference white clears blur caches, updates HDR params, and refilters.
    state.set_reference_white(604);
    assert!(state.gpu_compose_dumb(false).is_some());
    let after = state
        .render
        .gpu
        .as_mut()
        .unwrap()
        .core
        .canvas
        .dump_codes()
        .unwrap()
        .expect("HDR codes");
    assert_ne!(
        after, before,
        "frosted backdrop over HDR surface must update"
    );

    // Stopping HDR clears blur caches and restores the 203-nit SDR backdrop.
    assert!(output_color::stop(&mut state).is_some());
    state.dirty.add(rect);
    assert!(state.gpu_compose_dumb(false).is_some());
    let restored = state
        .render
        .gpu
        .as_mut()
        .unwrap()
        .core
        .canvas
        .dump()
        .unwrap();
    assert!(!restored.is_empty());
}

#[stilra_unit::test]
fn landed_scrgb_pq_readback_tracks_read_white_without_blowing_up_shadow() {
    let (display, mut state, _client) = hdr_state();
    state.set_reference_white(604);
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    attach_output_stream(&display, &mut state, XRGB8888);

    // Simulate a landed scRGB half-float PQ readback baked at 604 nits.
    {
        let hdr = state.surfaces[1].image.hdr.as_mut().unwrap();
        hdr.note_read_white(604.);
        assert!(!hdr.read_white_mismatch(604.));
        assert!(hdr.read_white_mismatch(203.));
    }

    state.dirty.add(rect);
    plan(&mut state, None);
    let at_604 = state.surfaces[1].image.pixels[0..4].to_vec();

    // Stopping HDR (without a live half-float buffer / GPU to re-read) keeps the SDR shadow
    // anchored to the baked read_white instead of blowing up by 604 / 203.
    assert!(output_color::stop(&mut state).is_some());
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    state.dirty.add(rect);
    plan(&mut state, None);
    assert_eq!(
        &state.surfaces[1].image.pixels[0..4],
        at_604.as_slice(),
        "landed relative PQ copy without re-read must stay anchored to baked read_white"
    );
}
