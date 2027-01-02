use std::os::unix::fs::FileExt;
use stilra_sys_vulkan::vk::Area;
use wayland_server::Resource;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::copies::{THRESHOLD, Waiting};
use wm_buffer::shm::{
    copies::Prepared,
    rows::{self, PendingRows},
};
use wm_commit::viewport::Swapped;
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_commit_pixels::lazy::renderer::GpuLazyRenderer;
use wm_commit_pixels::scaled::downscale::ScaledDownscaleSurfaceOps as _;
use wm_commit_pixels::scaled::texture::ScaledTextureSurfaceOps as _;
use wm_commit_pixels::shm::ShmSurfaceOps as _;
use wm_commit_pixels::shm_copy::ShmCopyStateLocal as _;
use wm_core::pixels::PixelStorage;
use wm_core_api::layout::Rect;
use wm_output::scale::surface::Placement;
use wm_state::State;
use wm_state::Surface;

const W: i32 = 512;
const H: i32 = 512;
const PHYS_W: i32 = 256;
const PHYS_H: i32 = 256;

fn setup_downscaled_lazy_surface(surface: &mut Surface, buffer: &Buffer, bounds: Rect) {
    let placement = Placement {
        subpixels: [0; 4],
        logical: (PHYS_W, PHYS_H),
        physical: (PHYS_W, PHYS_H),
        crop: (0, 0, W, H),
        transform: Default::default(),
    };
    surface.set_shm_image(Rect::new(0, 0, PHYS_W, PHYS_H), buffer);
    surface.mapped = true;
    surface.image.upload.lazy = true;
    surface.scaling.downscale.active = true;
    surface.scaling.placement = Some(placement);
    surface.scaling.resample = false;
    surface.scaling.other = Some(Box::new(Swapped {
        pixels: PixelStorage::default(),
        width: W,
        height: H,
    }));
    surface.scaling.gpu_pixels = Some(Default::default());
    let baseline = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
    surface.image.upload.rows.seed(baseline.hashes);
    surface.image.upload.rows.compared_pixels(true);
}

fn set_scaled_import_phase(surface: &mut Surface, importing: bool) {
    surface.scaling.resample = importing;
    surface.scaling.gpu_pixels = (!importing).then(Default::default);
    if let Some(other) = surface.scaling.other.as_deref_mut() {
        std::mem::swap(&mut other.width, &mut surface.image.w);
        std::mem::swap(&mut other.height, &mut surface.image.h);
    }
}

fn upload_linear_texture(renderer: &mut wm_state::GpuRenderer, id: u32, pixels: &[u8]) {
    let canvas = &mut renderer.core.canvas;
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .linear_texture(id, W as u32, H as u32, false)
        .unwrap();
    uploads
        .write(
            id,
            Area {
                x: 0,
                y: 0,
                width: W as u32,
                height: H as u32,
            },
            pixels,
            &[],
        )
        .unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.reap_completed().unwrap();
}

fn apply_hashed_downscaled_commit(
    state: &mut State,
    id: u32,
    buffer: &Buffer,
    bounds: Rect,
    waiting: &mut Waiting,
) {
    let ticket = state
        .submit_shm_copy(1, buffer, vec![bounds], true, waiting)
        .expect("downscaled full-buffer commit should submit hash-only job");
    assert_eq!(state.shm.copies.staging_bytes(), 0);
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(state.render.canvas());
    }

    assert!(ticket.ready());

    set_scaled_import_phase(&mut state.surfaces[1], true);
    assert!(state.lazy_commit_ok(1, buffer, bounds));
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(bounds);
    state.shm.applying = Some((id, ticket));
    assert!(state.commit_lazily(1, buffer, bounds));
}

fn submit_and_take_hashed_bands(
    state: &mut State,
    id: u32,
    buffer: &Buffer,
    bounds: Rect,
    waiting: &mut Waiting,
) -> Vec<Rect> {
    let ticket = state
        .submit_shm_copy(1, buffer, vec![bounds], true, waiting)
        .expect("downscaled full-buffer commit must submit hash-only job");
    assert_eq!(state.shm.copies.staging_bytes(), 0);
    while state.shm.copies.in_flight(id) > 0 {
        state.shm.copies.wait(None);
    }

    assert!(ticket.ready());

    let Prepared::Hashed { regions, diff, .. } = state.shm.copies.take(&ticket) else {
        panic!("downscaled hash-only commit must yield Prepared::Hashed");
    };

    assert!(regions.is_empty());

    state.surfaces[1]
        .image
        .upload
        .rows
        .bands(PendingRows::Hashed(diff), &[bounds], bounds, buffer, || {
            panic!("matching Prepared::Hashed must not re-read on the main thread")
        })
        .unwrap()
        .expect("hash-only diff must produce changed bands")
}

#[test]
fn downscaled_lazy_surface_hashes_off_thread_widens_bands_and_skips_unchanged_copies() {
    let Some(mut renderer) =
        wm_testbed::vulkan::renderer_with_selection(wm_gpu::options::Selection::Software, (W, H))
    else {
        return;
    };

    let bounds = Rect::new(0, 0, W, H);
    let bytes = W as usize * H as usize * 4;
    assert!(bytes >= THRESHOLD);

    let (display, mut state, _client_guard) = wm_testbed::cursor_state();
    let id = state.surfaces[1].id;
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    let initial = vec![23u8; bytes];
    buffer.file.write_all_at(&initial, 0).unwrap();

    upload_linear_texture(&mut renderer, id, &initial);
    state.render.gpu = Some(renderer);
    setup_downscaled_lazy_surface(&mut state.surfaces[1], &buffer, bounds);

    // Downscaled native-scaled lazy surface passes every gate bit and shm_copy_gate.
    assert!(!state.surfaces[1].cpu_resampled());
    assert!(
        state
            .render
            .gpu
            .as_ref()
            .unwrap()
            .takes_commits(&state.surfaces[1])
    );
    assert_eq!(state.texture_gate_with_upload(&state.surfaces[1], true), 0);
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

    apply_hashed_downscaled_commit(&mut state, id, buffer, bounds, &mut waiting);
    assert!(state.surfaces[1].damage.is_empty());
    assert_eq!(
        state.render.gpu.as_ref().unwrap().commit_extent(id),
        (0, None),
        "0 changed rows must copy 0 bytes into GPU staging"
    );

    set_scaled_import_phase(&mut state.surfaces[1], false);
    assert!(state.shm_copy_gate(1, buffer));

    // Mutate one row -> off-thread hash returns Prepared::Hashed and commit_lazily widens it.
    let changed_row = 120i32;
    buffer
        .file
        .write_all_at(
            &vec![91u8; W as usize * 4],
            (changed_row as usize * buffer.stride) as u64,
        )
        .unwrap();
    apply_hashed_downscaled_commit(&mut state, id, buffer, bounds, &mut waiting);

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

#[test]
fn downscaled_submit_uses_hash_only_and_widens_bands_without_gpu() {
    let bounds = Rect::new(0, 0, W, H);
    let bytes = W as usize * H as usize * 4;
    assert!(bytes >= THRESHOLD);

    let (_display, mut state, _client_guard) = wm_testbed::cursor_state();
    let id = state.surfaces[1].id;
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    buffer.file.write_all_at(&vec![23u8; bytes], 0).unwrap();

    setup_downscaled_lazy_surface(&mut state.surfaces[1], &buffer, bounds);
    assert!(!state.surfaces[1].cpu_resampled());
    assert_eq!(state.texture_gate_with_upload(&state.surfaces[1], true), 0);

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
    let bands = submit_and_take_hashed_bands(&mut state, id, &buffer, bounds, &mut waiting);
    assert!(bands.is_empty());
    state.surfaces[1].damage.clear();
    state.surfaces[1].widen_downscale_damage(bounds);
    assert!(state.surfaces[1].damage.is_empty());

    // Mutate one row -> worker returns Prepared::Hashed with 1 row, widened by downscale margin.
    let changed_row = 120i32;
    buffer
        .file
        .write_all_at(
            &vec![91u8; W as usize * 4],
            (changed_row as usize * buffer.stride) as u64,
        )
        .unwrap();
    let bands = submit_and_take_hashed_bands(&mut state, id, &buffer, bounds, &mut waiting);
    assert_eq!(bands, [Rect::new(0, changed_row, W, 1)]);

    let surface = &mut state.surfaces[1];
    surface.damage.clear();
    bands.iter().for_each(|band| surface.damage.add(*band));
    surface.widen_downscale_damage(bounds);

    let expected = Rect::new(0, changed_row, W, 1).inset_by(-4).clip(bounds);
    assert_eq!(surface.damage.iter().collect::<Vec<_>>(), [expected]);
}
