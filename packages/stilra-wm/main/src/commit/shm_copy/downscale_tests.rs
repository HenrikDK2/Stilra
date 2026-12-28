use super::*;
use crate::scale::surface::Placement;
use std::os::unix::fs::FileExt;
use stilra_sys_vulkan::vk::Area;
use wm_buffer::shm::rows;

const W: i32 = 512;
const H: i32 = 512;
const PHYS_W: i32 = 256;
const PHYS_H: i32 = 256;

#[stilra_unit::test]
fn downscaled_lazy_surface_hashes_off_thread_widens_bands_and_skips_unchanged_copies() {
    let Some(mut renderer) =
        crate::gpu::test_vulkan::renderer_with_selection(crate::gpu::Selection::Software, (W, H))
    else {
        return;
    };

    let bounds = Rect::new(0, 0, W, H);
    let bytes = W as usize * H as usize * 4;
    assert!(bytes >= THRESHOLD);

    let (display, mut state, _client_guard) = crate::backend::kms::cursor_state();
    let id = state.surfaces[1].id;
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    let initial = vec![23u8; bytes];
    buffer.file.write_all_at(&initial, 0).unwrap();

    let canvas = &mut renderer.core.canvas;
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(id, W as u32, H as u32, false).unwrap();
    uploads
        .write(
            id,
            Area {
                x: 0,
                y: 0,
                width: W as u32,
                height: H as u32,
            },
            &initial,
            &[],
        )
        .unwrap();
    drop(uploads.paint().submit().unwrap());
    canvas.reap_completed().unwrap();
    state.render.gpu = Some(renderer);

    let placement = Placement {
        subpixels: [0; 4],
        logical: (PHYS_W, PHYS_H),
        physical: (PHYS_W, PHYS_H),
        crop: (0, 0, W, H),
        transform: Default::default(),
    };
    let surface = &mut state.surfaces[1];
    surface.set_shm_image(bounds, &buffer);
    surface.mapped = true;
    surface.image.upload.lazy = true;
    surface.scaling.downscale.active = true;
    surface.scaling.placement = Some(placement);
    let baseline = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
    surface.image.upload.rows.seed(baseline.hashes);
    surface.image.upload.rows.compared_pixels(true);

    // Downscaled lazy surface passes shm_copy_gate now that it submits hash-only jobs.
    assert!(state.shm_copy_gate(1, &buffer));

    // Partial damage returns None so unwidened copies are never submitted.
    let mut waiting = Waiting::default();
    assert!(
        state
            .submit_shm_copy(
                1,
                &buffer,
                vec![Rect::new(0, 0, 64, 64)],
                true,
                &mut waiting
            )
            .is_none()
    );

    // Unchanged full-buffer commit hashes off-thread with 0 staging and copies 0 bytes.
    let res = client
        .create_resource::<wayland_server::protocol::wl_buffer::WlBuffer, _, State>(
            &display.handle(),
            1,
            buffer,
        )
        .unwrap();
    let buffer = res.data::<Buffer>().unwrap();

    let t1 = state
        .submit_shm_copy(1, buffer, vec![bounds], true, &mut waiting)
        .expect("downscaled full-buffer commit should submit hash-only job");
    assert_eq!(state.shm.copies.staging_bytes(), 0);
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(state.render.canvas());
    }

    assert!(t1.ready());

    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(bounds);
    state.shm.applying = Some((id, t1));
    assert!(state.commit_lazily(1, buffer, bounds));
    assert!(state.surfaces[1].damage.is_empty());
    assert_eq!(
        state.render.gpu.as_ref().unwrap().commit_extent(id),
        (0, None),
        "0 changed rows must copy 0 bytes into GPU staging"
    );

    // Mutate one row -> off-thread hash returns Prepared::Hashed and commit_lazily widens it.
    let changed_row = 120i32;
    buffer
        .file
        .write_all_at(
            &vec![91u8; W as usize * 4],
            (changed_row as usize * buffer.stride) as u64,
        )
        .unwrap();
    let t2 = state
        .submit_shm_copy(1, buffer, vec![bounds], true, &mut waiting)
        .expect("downscaled changed commit should submit hash-only job");
    assert_eq!(state.shm.copies.staging_bytes(), 0);
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(state.render.canvas());
    }

    assert!(t2.ready());

    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(bounds);
    state.shm.applying = Some((id, t2));
    assert!(state.commit_lazily(1, buffer, bounds));

    // 512 -> 256 downscale margin is scale(512, 256) / 2 + 3 = 4 texels above and below.
    let expected = Rect::new(0, changed_row, W, 1).inset_by(-4).clip(bounds);
    assert_eq!(
        state.surfaces[1].damage.iter().collect::<Vec<_>>(),
        vec![expected],
        "changed band from off-thread Prepared::Hashed must be widened by downscale margin"
    );
    assert_eq!(
        state.render.gpu.as_ref().unwrap().commit_extent(id),
        (1, Some(expected))
    );
}

#[stilra_unit::test]
fn downscaled_submit_uses_hash_only_and_widens_bands_without_gpu() {
    use wm_buffer::shm::{copies::Prepared, rows::PendingRows};

    let bounds = Rect::new(0, 0, W, H);
    let bytes = W as usize * H as usize * 4;
    assert!(bytes >= THRESHOLD);

    let (_display, mut state, _client_guard) = crate::backend::kms::cursor_state();
    let id = state.surfaces[1].id;
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    buffer.file.write_all_at(&vec![23u8; bytes], 0).unwrap();

    let placement = Placement {
        subpixels: [0; 4],
        logical: (PHYS_W, PHYS_H),
        physical: (PHYS_W, PHYS_H),
        crop: (0, 0, W, H),
        transform: Default::default(),
    };
    let surface = &mut state.surfaces[1];
    surface.set_shm_image(bounds, &buffer);
    surface.mapped = true;
    surface.image.upload.lazy = true;
    surface.scaling.downscale.active = true;
    surface.scaling.placement = Some(placement);
    let baseline = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
    surface.image.upload.rows.seed(baseline.hashes);
    surface.image.upload.rows.compared_pixels(true);

    // Partial damage returns None so unwidened copies are never submitted.
    let mut waiting = Waiting::default();
    assert!(
        state
            .submit_shm_copy(
                1,
                &buffer,
                vec![Rect::new(0, 0, 64, 64)],
                true,
                &mut waiting
            )
            .is_none()
    );

    // Unchanged full-buffer commit submits hash-only job with 0 staging bytes.
    let t1 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut waiting)
        .expect("downscaled full-buffer commit must submit hash-only job");
    assert_eq!(state.shm.copies.staging_bytes(), 0);
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(None);
    }

    assert!(t1.ready());

    let Prepared::Hashed { regions, diff, .. } = state.shm.copies.take(&t1) else {
        panic!("downscaled hash-only commit must yield Prepared::Hashed");
    };

    assert!(regions.is_empty());

    let surface = &mut state.surfaces[1];
    let bands = surface
        .image
        .upload
        .rows
        .bands(
            PendingRows::Hashed(diff),
            &[bounds],
            bounds,
            &buffer,
            || panic!("matching Prepared::Hashed must not re-read on the main thread"),
        )
        .unwrap()
        .expect("unchanged commit must produce empty changed bands");
    assert!(bands.is_empty());
    surface.damage.clear();
    surface.widen_downscale_damage(bounds);
    assert!(surface.damage.is_empty());

    // Mutate one row -> worker returns Prepared::Hashed with 1 row, widened by downscale margin.
    let changed_row = 120i32;
    buffer
        .file
        .write_all_at(
            &vec![91u8; W as usize * 4],
            (changed_row as usize * buffer.stride) as u64,
        )
        .unwrap();
    let t2 = state
        .submit_shm_copy(1, &buffer, vec![bounds], true, &mut waiting)
        .expect("changed downscaled commit must submit hash-only job");
    assert_eq!(state.shm.copies.staging_bytes(), 0);
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(None);
    }

    let Prepared::Hashed { regions, diff, .. } = state.shm.copies.take(&t2) else {
        panic!("single-row changed commit must yield Prepared::Hashed");
    };

    assert!(regions.is_empty());

    let surface = &mut state.surfaces[1];
    let bands = surface
        .image
        .upload
        .rows
        .bands(
            PendingRows::Hashed(diff),
            &[bounds],
            bounds,
            &buffer,
            || panic!("matching Prepared::Hashed must not re-read on the main thread"),
        )
        .unwrap()
        .expect("single changed row must produce one changed band");
    assert_eq!(bands, [Rect::new(0, changed_row, W, 1)]);
    surface.damage.clear();
    bands.iter().for_each(|band| surface.damage.add(*band));
    surface.widen_downscale_damage(bounds);

    let expected = Rect::new(0, changed_row, W, 1).inset_by(-4).clip(bounds);
    assert_eq!(surface.damage.iter().collect::<Vec<_>>(), [expected]);
}
