use super::*;
use wm::testing::internals::commit::apply::ApplyStateOps as _;
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_commit_pixels::lazy::renderer::GpuLazyRenderer;
use wm_commit_pixels::scaled::downscale::ScaledDownscaleSurfaceOps as _;
use wm_gpu_frame::compose::GpuCompose;
use wm_gpu_scene::retention::snapshot::{RetentionSnapshot as _, RetentionSnapshotStateOps as _};
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_ops_base::pixels::PhysicalPixels as _;
use wm_output::scale::surface::Placement;
use wm_state::GpuRenderer as Renderer;

const BUFFER: (i32, i32) = (2048, 1536);
const TARGET: (i32, i32) = (1024, 768);

fn parked(surface: &mut Surface) {
    image(surface, true);
    surface.image.alpha = false;
    surface.visual = None;
    (surface.image.w, surface.image.h) = TARGET;
    let (width, height) = BUFFER;
    let mut pixels = PixelStorage::new((width * height * 4) as usize);
    pixels.fill(87);
    surface.scaling.other = Some(Box::new(Swapped {
        width,
        height,
        pixels,
    }));
    surface.scaling.current.buffer_scale = 2;
    surface.scaling.pending = surface.scaling.current;
    surface.scaling.placement = Some(Placement {
        subpixels: [0; 4],
        crop: (0, 0, width, height),
        logical: TARGET,
        physical: TARGET,
        transform: Default::default(),
    });
}

#[stilra_unit::test]
fn hidden_downscale_requires_complete_cpu_image_and_no_readers() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    parked(&mut state.surfaces[1]);
    let eligible = |s: &State| s.can_park_downscaled(&s.surfaces[1], u64::MAX);
    assert!(eligible(&state));
    state.surfaces[1].captured = true;
    assert!(!eligible(&state));
    state.surfaces[1].captured = false;
    state.surfaces[1].scaling.gpu_pixels = None;
    assert!(!eligible(&state));
    state.surfaces[1].scaling.gpu_pixels = Some(Default::default());
    state.surfaces[1].scaling.other.as_mut().unwrap().pixels = PixelStorage::new(4);
    assert!(!eligible(&state));
}

fn assert_compacted(state: &State) {
    let surface = &state.surfaces[1];
    assert!(!surface.native_pixels_held());
    assert!(!surface.image.upload.lazy);
    assert_eq!(
        surface.image.pixels.len(),
        (TARGET.0 * TARGET.1 * 4) as usize
    );
    assert_eq!(surface.image.pixels[0], 87);
    assert_eq!(surface.scaling.downscale.snapshot_buffer, Some(BUFFER));
}

#[stilra_unit::test]
fn hidden_downscale_uploads_once_and_reveals_partial_commits() {
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut gpu = Renderer::new(wm_gpu::Renderer::new(Canvas::new(graphics, 8, 4).unwrap()));
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.w = 8;
    state.h = 4;
    state.dirty = wm_core::damage::Damage::new(8, 4);
    parked(&mut state.surfaces[1]);
    let id = state.surfaces[1].id;
    let draw = |gpu: &mut Renderer, state: &mut State| {
        state.dirty.add(state.bounds());
        drop(gpu.draw(state).unwrap());
        gpu.core.canvas.completed().unwrap();
        gpu.core.canvas.reap_completed().unwrap();
    };

    draw(&mut gpu, &mut state);
    assert!(state.surfaces[1].native_pixels_held());
    assert_eq!(
        state.sync.poll.wait_timeout(5000).unwrap(),
        Some(wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT)
    );
    state.render.gpu = Some(gpu);
    state.collect_hidden_snapshot();
    assert_eq!(state.sync.poll.wait_timeout(0).unwrap(), None);
    let mut gpu = state.render.gpu.take().unwrap();
    assert_compacted(&state);
    draw(&mut gpu, &mut state);
    assert!(!state.surfaces[1].image.upload.lazy);
    state.surfaces[1].rect = Some(state.bounds());
    draw(&mut gpu, &mut state);
    assert!(state.surfaces[1].image.upload.lazy);
    assert!(gpu.takes_commits(&state.surfaces[1]));
    assert!(state.surfaces[1].downscaled());
    assert!(gpu.core.canvas.downscale_target_matches(id, (1024, 768)));
    // A new native source can have an unchanged physical placement.
    state.surfaces[1].scaling.other.as_mut().unwrap().width += 1;
    assert!(!gpu.takes_commits(&state.surfaces[1]));
    state.surfaces[1].scaling.other.as_mut().unwrap().width -= 1;
    let mut short = gpu.core.canvas.commit_detach(id, 4).unwrap();
    short.target().unwrap().bytes().fill(99);
    let mut regions = vec![(Rect::new(0, 0, 16, 16), short)];
    assert!(!gpu.commit_prepared(id, &mut regions));
    assert_eq!(gpu.commit_extent(id).0, 0);
    state.surfaces[1].rect = None;
    gpu.commit_rows(id, Rect::new(0, 0, 16, 16))
        .unwrap()
        .fill(42);
    // Capture may read the texture before the native damage is submitted.
    let pending = gpu
        .read_pixels(id, (TARGET.0 * TARGET.1 * 4) as usize)
        .unwrap();
    assert_eq!(pending[0], 42);
    assert_eq!(pending[8 * 4], 87);
    draw(&mut gpu, &mut state);
    assert_eq!(gpu.commit_extent(id).0, 0);
    assert!(gpu.core.canvas.downscale_target_matches(id, (1024, 768)));
    gpu.core.canvas.reap_completed().unwrap();
    state.surfaces[1].rect = Some(state.bounds());
    draw(&mut gpu, &mut state);
    assert_eq!(gpu.core.canvas.texture_counts().1, 0);
    for _ in 0..2 {
        state.surfaces[1].rect = None;
        draw(&mut gpu, &mut state);
        assert!(gpu.takes_commits(&state.surfaces[1]));
        state.surfaces[1].rect = Some(state.bounds());
        draw(&mut gpu, &mut state);
        assert!(state.surfaces[1].image.upload.lazy);
        assert!(state.surfaces[1].image.pixels.is_empty());
    }
    let pixels = gpu
        .read_pixels(id, (TARGET.0 * TARGET.1 * 4) as usize)
        .unwrap();
    assert_eq!(pixels[0], 42);
    assert_eq!(pixels[8 * 4], 87);
    assert_eq!(pixels[pixels.len() - 4], 87);
    assert_eq!(pixels[pixels.len() - 1], 255);
}

#[stilra_unit::test]
fn hidden_downscale_does_not_retry_or_grow_while_hidden() {
    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let canvas = Canvas::new(graphics, 8, 4).unwrap();
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    parked(&mut state.surfaces[0]);
    parked(&mut state.surfaces[1]);
    let holds = Default::default();
    let mut retention = Retention::default();
    assert_eq!(retention.prepare(&state, &canvas, &holds), Some(0));
    // Simulate skipping submission entirely. Neither source can be released.
    assert_eq!(retention.prepare(&state, &canvas, &holds), None);
    assert!(state.surfaces[..2].iter().all(Surface::native_pixels_held));
    state.surfaces[0].mapped = false;
    assert_eq!(retention.prepare(&state, &canvas, &holds), None);
    assert_eq!(retention.prepare(&state, &canvas, &holds), Some(1));
}

#[stilra_unit::test]
fn hidden_downscale_failed_submission_keeps_the_only_copy() {
    use wm_gpu_frame::lost::Point;

    let Ok(device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut gpu = Renderer::new(wm_gpu::Renderer::new(Canvas::new(graphics, 8, 4).unwrap()));
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.w = 8;
    state.h = 4;
    state.dirty = wm_core::damage::Damage::new(8, 4);
    state.dirty.add(state.bounds());
    parked(&mut state.surfaces[1]);
    let path = std::env::temp_dir().join(format!("wm-park-loss-{}", std::process::id()));
    std::fs::File::create_new(&path).unwrap();
    wm_gpu_frame::lost::simulate(Point::Submit, path);
    let error = gpu.draw(&mut state).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    let surface = &state.surfaces[1];
    assert!(!surface.downscaled());
    assert!(!surface.image.upload.lazy);
    assert!(surface.native_pixels_held());
    assert_eq!(surface.native_scaled_image().unwrap().pixels[0], 87);
}

#[stilra_unit::test]
fn hidden_downscale_waits_for_quiet_frames_after_input() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    parked(&mut state.surfaces[1]);
    let eligible = |s: &State, now| s.can_park_downscaled(&s.surfaces[1], now);
    state.note_input();
    assert!(!eligible(&state, u64::MAX));
    let now = stilra_sys::time::monotonic_ns();
    state.idle_after_dispatch();
    assert!(!eligible(&state, now + 499_000_000));
    assert!(eligible(&state, u64::MAX));
    state.session.greeter = true;
    assert!(!eligible(&state, u64::MAX));
}

#[stilra_unit::test]
fn hidden_downscale_discards_stale_results_and_revokes_on_write() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    parked(&mut state.surfaces[1]);
    let mut retention = Retention {
        parked: Some(state.surfaces[1].id),
        ..Default::default()
    };
    retention.start_snapshot(&state, 1).unwrap();
    state.surfaces[1].commit_generation += 1;
    assert_eq!(
        state.sync.poll.wait_timeout(5000).unwrap(),
        Some(wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT)
    );
    assert!(retention.finished_snapshot(&state).is_none());
    assert!(state.surfaces[1].native_pixels_held());

    retention.start_snapshot(&state, 1).unwrap();
    let client = state.surfaces[1].obj.client().unwrap();
    let replacement = client
        .create_resource::<WlBuffer, _, State>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, 8, 4),
        )
        .unwrap();
    state.surfaces[1].dma.current = Some(replacement);
    assert_eq!(
        state.sync.poll.wait_timeout(5000).unwrap(),
        Some(wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT)
    );
    assert!(retention.finished_snapshot(&state).is_none());
    state.surfaces[1].dma.current = None;

    retention.start_snapshot(&state, 1).unwrap();
    state.surfaces[1].scaling.other.as_mut().unwrap().pixels[0] = 45;
    state.surfaces[1].rect = Some(state.bounds());
    assert_eq!(
        state.sync.poll.wait_timeout(5000).unwrap(),
        Some(wm_gpu_scene::retention::snapshot::HIDDEN_SNAPSHOT)
    );
    assert!(retention.finished_snapshot(&state).is_none());
    assert_eq!(
        state.surfaces[1].native_scaled_image().unwrap().pixels[0],
        45
    );
}

#[stilra_unit::test]
fn hidden_downscale_new_partial_attachment_replaces_the_whole_snapshot() {
    use std::os::unix::fs::FileExt;
    use wm_buffer::staged::Update;
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, 8, 4);
    let mut expected = [17, 43, 109, 255].repeat(32);
    expected[..4].copy_from_slice(&[42, 55, 66, 255]);
    buffer.file.write_all_at(&expected, 0).unwrap();
    let resource = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, buffer)
        .unwrap();
    surface.drag.role = true;
    surface.mapped = true;
    surface.image.committed = true;
    surface.image.w = 8;
    surface.image.h = 4;
    surface.image.alpha = false;
    surface.image.pixels = PixelStorage::new(8 * 4 * 4);
    surface.image.pixels.fill(77);
    surface.scaling.downscale.snapshot_buffer = Some((16, 8));
    surface.staged.buffer = Update::Set(resource);
    surface.damage.clear();
    surface.damage.add(Rect::new(0, 0, 1, 1));
    state.apply_commit(1);
    let surface = &state.surfaces[1];
    assert!(surface.scaling.downscale.snapshot_buffer.is_none());
    assert_eq!(&surface.physical_pixels()[..], expected.as_slice());
}
