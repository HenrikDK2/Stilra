use std::sync::Arc;
use std::{fs::File, os::unix::fs::FileExt, sync::Weak as SyncWeak};
use stilra_sys::memory::Mapping;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::shm::rows;
use wm_buffer::{shm::Buffer, staged::Update};
use wm_commit_model::shm_source::Attachment;
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_commit_pixels::lazy_leave::{LazyLeaveStateOps as _, LazyLeaveSurfaceOps as _};
use wm_commit_pixels::scaled::rescale::ScaledRescaleStateOps as _;
use wm_commit_pixels::shm::ShmSurfaceOps as _;
use wm_commit_pixels::shm_restore::{ShmRestoreStateOps as _, ShmRestoreSurfaceOps as _};
use wm_core::pixels::PixelStorage;
use wm_core_api::layout::Rect;
use wm_ops_base::pixels::PhysicalPixels as _;
use wm_state::Configure;
use wm_state::State;
use wm_testbed::SurfaceData;

/// What the row table knows of the last commit.
#[derive(Clone, Copy)]
enum Known {
    /// The whole image was damaged at once.
    Every,
    /// Later commits damaged only the first row.
    AllButFirst,
    /// Drawn once, or read back since.
    Nothing,
}

/// A texture-only surface showing `image`, whose client then destroyed the buffer.
struct Idle {
    state: State,
    file: Arc<File>,
    mapping: SyncWeak<Mapping>,
}

fn idle((w, h): (i32, i32), image: &[u8], known: Known) -> Idle {
    let (mut display, mut state, _client) = wm_testbed::cursor_state();
    let handle = display.handle();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, w, h);
    let file = buffer.file.clone();
    let mapping = Arc::downgrade(&buffer.map);
    file.write_all_at(image, 0).unwrap();
    let bounds = Rect::new(0, 0, w, h);
    surface.set_shm_image(bounds, &buffer);
    surface.image.upload.lazy = true;

    if !matches!(known, Known::Nothing) {
        let rows = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
        surface.image.upload.rows.seed(rows.hashes);
    }

    if matches!(known, Known::AllButFirst) {
        surface.image.upload.rows.uploaded(&[Rect::new(0, 0, w, 1)]);
    }

    let resource = client
        .create_resource::<WlBuffer, _, State>(&handle, 1, buffer)
        .unwrap();
    surface.note_shm_source(&resource);
    handle
        .backend_handle()
        .destroy_object::<State>(&resource.id())
        .unwrap();
    drop(resource);
    // Drain the pending destructor even though this client has no requests ready.
    if let Err(error) = display
        .backend()
        .dispatch_single_client(&mut state, client.id())
    {
        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    }

    Idle {
        state,
        file,
        mapping,
    }
}

#[test]
fn an_idle_window_is_restored_however_it_was_drawn() {
    // A thumbnail, and a window of 1.2 MiB.
    for (w, h) in [(32, 3), (640, 480)] {
        for known in [Known::Every, Known::AllButFirst, Known::Nothing] {
            let image = vec![0x67; (w * h * 4) as usize];
            let mut idle = idle((w, h), &image, known);
            idle.state.forget_lazy_pixels();
            let surface = &idle.state.surfaces[1];
            assert!(!surface.image.upload.lost);
            assert_eq!(&*surface.image.pixels, &image[..]);
        }
    }
}

#[test]
fn a_known_row_the_client_reused_is_not_shown() {
    for known in [Known::Every, Known::AllButFirst] {
        let image = [0x67; 32 * 4 * 3];
        let mut idle = idle((32, 3), &image, known);
        // The client repurposed the final pixel of its released pool.
        idle.file
            .write_all_at(&[0x99], image.len() as u64 - 1)
            .unwrap();
        idle.state.forget_lazy_pixels();
        let surface = &idle.state.surfaces[1];
        assert!(surface.image.upload.lost);
        assert!(surface.image.pixels.iter().all(|&pixel| pixel == 0));
    }
}

#[test]
fn a_kept_pool_outlives_recovery_and_readback_but_not_its_image() {
    let mut idle = idle((32, 3), &[0x67; 32 * 4 * 3], Known::Every);
    idle.state.surfaces[1].image.upload.rows.discard();
    idle.state.forget_lazy_pixels();
    assert!(
        idle.mapping.upgrade().is_some(),
        "the next loss needs it again"
    );

    idle.state.surfaces[1].staged.buffer = Update::Clear;
    idle.state.leave_lazy_for_other_buffer(1, false);
    assert!(
        idle.mapping.upgrade().is_none(),
        "a detached image left its pool charged"
    );
}

#[test]
fn a_client_short_of_budget_has_no_buffer_kept() {
    let (display, mut state, _client) = wm_testbed::cursor_state();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    // More than half of the 256 pools a client may hold.
    let _others: Vec<_> = (0..130).map(|_| Buffer::test_shm(&client, 1, 1)).collect();
    let resource = client
        .create_resource::<WlBuffer, _, State>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, 2, 1),
        )
        .unwrap();
    surface.note_shm_source(&resource);
    assert!(matches!(
        surface.image.upload.source.as_ref().unwrap().buffer,
        Attachment::Live(_)
    ));
}

#[test]
fn only_pools_the_client_dropped_count_as_kept() {
    let image = vec![7; 64 * 64 * 4];
    let Idle { state, file, .. } = idle((64, 64), &image, Known::Nothing);

    // Somebody else still holds the pool: keeping it costs nothing.
    assert_eq!(state.kept_shm_bytes(), 0);
    drop(file);
    assert_eq!(state.kept_shm_bytes(), image.len());
}

/// `idle` at buffer scale 2 on an output of scale 1, drawn from the smaller copy of its image
/// that a hidden or rarely drawn window keeps.
fn shrunk((w, h): (i32, i32), image: &[u8], known: Known) -> Idle {
    let mut idle = idle((w, h), image, known);
    let surface = &mut idle.state.surfaces[1];
    surface.image.upload.lazy = false;
    surface.image.committed = true;
    surface.scaling.current.buffer_scale = 2;
    surface.scaling.other = Some(Box::new(wm_commit::viewport::Swapped {
        pixels: PixelStorage::default(),
        width: w,
        height: h,
    }));
    surface.scaling.gpu_pixels = Some(Default::default());
    (surface.image.w, surface.image.h) = (w / 2, h / 2);
    let mut small = PixelStorage::new((w * h) as usize);
    small.fill(0x55);
    surface.install_downscale_snapshot(small);

    idle
}

/// One dark and one bright column in turn: any scaling blurs them.
fn stripes((w, h): (i32, i32)) -> Vec<u8> {
    [[0u8; 4], [255; 4]].concat().repeat((w * h / 2) as usize)
}

#[test]
fn a_shrunk_window_is_sharp_again_when_the_scale_goes_up() {
    let size = (32, 16);
    for known in [Known::Every, Known::AllButFirst, Known::Nothing] {
        let image = stripes(size);
        let mut idle = shrunk(size, &image, known);
        idle.state.surfaces[1].scale = wm_output::scale::Scale::from_120(240);
        idle.state.rescale_image(1);
        let surface = &idle.state.surfaces[1];
        assert_eq!((surface.image.w, surface.image.h), size);
        assert!(surface.physical_pixels()[..] == image[..], "blurred");
        assert_eq!(surface.scaling.downscale.snapshot_buffer, None);
    }
}

#[test]
fn a_shrunk_window_keeps_its_copy_when_the_client_reused_the_buffer() {
    let size = (32, 16);
    let image = stripes(size);
    let mut idle = shrunk(size, &image, Known::Every);
    idle.file
        .write_all_at(&[0x99], image.len() as u64 - 1)
        .unwrap();
    idle.state.surfaces[1].scale = wm_output::scale::Scale::from_120(240);
    idle.state.rescale_image(1);
    let surface = &idle.state.surfaces[1];
    assert_eq!((surface.image.w, surface.image.h), size);
    assert!(surface.physical_pixels().iter().all(|&byte| byte == 0x55));
    assert_eq!(surface.scaling.downscale.snapshot_buffer, Some(size));
}

#[test]
fn wallpaper_layer_drops_pool_instead_of_pinning_and_requests_repaint_on_loss() {
    use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

    let (mut display, mut state, _client) = wm_testbed::cursor_state();
    let handle = display.handle();
    let (w, h) = (64, 64);
    let image = vec![0x42; (w * h * 4) as usize];

    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let layer = client
        .create_resource::<ZwlrLayerSurfaceV1, _, State>(&handle, 1, SurfaceData)
        .unwrap();
    surface.layer_shell.role = Some(layer);
    surface.layer_shell.namespace = "wallpaper".into();
    surface.configures.sent = Some(Configure {
        w,
        h,
        active: false,
        fullscreen: false,
    });

    let buffer = Buffer::test_shm(&client, w, h);
    let file = buffer.file.clone();
    let mapping = Arc::downgrade(&buffer.map);
    file.write_all_at(&image, 0).unwrap();
    let bounds = Rect::new(0, 0, w, h);
    surface.set_shm_image(bounds, &buffer);
    surface.image.upload.lazy = true;

    let resource = client
        .create_resource::<WlBuffer, _, State>(&handle, 1, buffer)
        .unwrap();
    surface.note_shm_source(&resource);
    assert!(matches!(
        surface.image.upload.source.as_ref().unwrap().buffer,
        Attachment::Live(_)
    ));

    // Non-wallpaper layer surfaces still keep their last attachment for GPU recovery.
    let panel_buffer = client
        .create_resource::<WlBuffer, _, State>(&handle, 1, Buffer::test_shm(&client, 8, 8))
        .unwrap();
    surface.layer_shell.namespace = "panel".into();
    surface.note_shm_source(&panel_buffer);
    assert!(matches!(
        surface.image.upload.source.as_ref().unwrap().buffer,
        Attachment::Kept(_)
    ));
    surface.layer_shell.namespace = "wallpaper".into();
    surface.note_shm_source(&resource);
    drop(panel_buffer);

    handle
        .backend_handle()
        .destroy_object::<State>(&resource.id())
        .unwrap();
    drop(resource);
    if let Err(error) = display
        .backend()
        .dispatch_single_client(&mut state, client.id())
    {
        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    }

    drop(file);
    assert_eq!(state.kept_shm_bytes(), 0);
    assert!(
        mapping.upgrade().is_none(),
        "wallpaper pool mapping must be released once the client drops its buffer"
    );

    let serial_before = state.serial;
    state.forget_lazy_pixels();
    let surface = &state.surfaces[1];
    assert!(surface.image.upload.lost);
    assert_eq!(
        state.serial,
        serial_before.wrapping_add(1),
        "GPU loss must send a layer configure so stilra-wallpaper repaints"
    );
}
