use super::*;
use crate::render::direct::DirectPresent;
use std::{borrow::Cow, os::unix::fs::FileExt, time::Duration};
use wayland_server::protocol::wl_buffer::WlBuffer;

const WIDTH: i32 = 512;
const HEIGHT: i32 = 512;

fn inline(
    rows: &mut diff::RowHistory,
    buffer: &Buffer,
    map: &Mapping,
    bounds: Rect,
) -> Result<Option<Vec<Rect>>, ()> {
    rows.bands(diff::PendingRows::Inline, &[bounds], bounds, buffer, || {
        Some(map)
    })
}

fn pool(state: &State) -> Buffer {
    let client = state.surfaces[1].obj.client().unwrap();
    let mut buffer = Buffer::test_shm(&client, WIDTH + 1, HEIGHT);
    buffer.w = WIDTH;
    restore(&buffer);
    buffer
}

fn restore(buffer: &Buffer) {
    buffer
        .file
        .write_all_at(&vec![83; buffer.stride * buffer.h as usize], 0)
        .unwrap();
}

fn poison(buffer: &Buffer) {
    buffer.file.set_len(0).unwrap();
    assert!(!packed::copy_mapping(
        &buffer.map,
        &buffer.file,
        0,
        buffer.stride,
        WIDTH as usize * 4,
        &mut vec![0; WIDTH as usize * HEIGHT as usize * 4],
    ));
    assert_poisoned(&buffer.map);
}

fn assert_poisoned(map: &Mapping) {
    assert!(!map.read_image(0, 4, 4, 1, |_| {
        panic!("a poisoned mapping must not call its reader")
    }));
}

#[stilra_unit::test]
fn failed_full_image_worker_recovers_through_inline_buffer_import() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = pool(&state);
    let client = state.surfaces[1].obj.client().unwrap();
    let resource = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, buffer)
        .unwrap();
    let buffer = resource.data::<Buffer>().unwrap();
    let id = state.surfaces[1].id;
    // The CPU-resample path also takes prepared full-image storage without a GPU.
    state.surfaces[1].scaling.resample = true;
    buffer.file.set_len(0).unwrap();
    let ticket = state
        .submit_pixel_copy(id, buffer, (WIDTH, HEIGHT), true)
        .unwrap();
    let worker = state.shm.copies.worker.as_ref().unwrap();
    assert!(stilra_sys::event::wait_readable(worker.as_fd(), Duration::from_secs(5)).unwrap());
    state.shm.copies.collect(None);
    assert!(ticket.ready());
    let record = state
        .shm
        .copies
        .records
        .iter()
        .find(|r| r.id == ticket.id)
        .unwrap();
    assert_eq!(record.result, Some(false));
    assert_eq!(record.pixel_size, Some((WIDTH, HEIGHT)));
    assert_poisoned(&buffer.map);

    restore(buffer);
    state.shm.applying = Some((id, ticket));
    let attachment = DirectPresent::from_resource(&resource).unwrap();
    let copied = state.import_shm(1, &attachment, false);
    assert!(
        state.shm.applying.is_none(),
        "the real Inline fallback was not consumed"
    );
    assert!(state.shm.copies.records.is_empty());
    assert_poisoned(&buffer.map);
    assert!(
        copied,
        "Buffer fallback requires native process_vm copy permission"
    );
    assert_eq!(
        state.surfaces[1].pixels.len(),
        WIDTH as usize * HEIGHT as usize * 4
    );
    assert!(state.surfaces[1].pixels.iter().all(|&byte| byte == 83));
}

#[stilra_unit::test]
fn background_diff_job_recovers_before_hashing() {
    let (_display, state, _client) = crate::backend::kms::cursor_state();
    let buffer = pool(&state);
    let bounds = Rect::new(0, 0, WIDTH, HEIGHT);
    let expected = diff::diff(&buffer.map, 0, buffer.stride, bounds, &[], 7)
        .unwrap()
        .hashes;
    poison(&buffer);
    restore(&buffer);
    let worker = Background::with_jobs("recover-diff", run).unwrap();
    worker.submit(Job {
        id: 1,
        surface: state.surfaces[1].id,
        state: Arc::new(AtomicU8::new(QUEUED)),
        file: buffer.file.clone(),
        map: buffer.map.clone(),
        stride: buffer.stride,
        parts: Vec::new(),
        pixel_job: None,
        diff: Some(diff::Request {
            rect: bounds,
            source: 0,
            previous: expected.clone(),
            epoch: 7,
            allow_abort: false,
        }),
    });
    assert!(stilra_sys::event::wait_readable(worker.as_fd(), Duration::from_secs(5)).unwrap());
    let mut results = Vec::new();
    worker.finished(&mut results);
    assert_eq!(results.len(), 1);
    let done = results.pop().unwrap();
    assert!(done.ran && done.ok);
    let diff = done.diff.unwrap();
    assert_eq!(diff.hashes, expected);
    assert_eq!(diff.bands, Some(Vec::new()));
    assert_poisoned(&buffer.map);
}

#[stilra_unit::test]
fn newly_faulted_diff_and_copy_view_fails_until_the_next_attempt() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = pool(&state);
    let bounds = Rect::new(0, 0, WIDTH, HEIGHT);
    let view = buffer.read_mapping().unwrap();
    assert!(matches!(view, Cow::Borrowed(_)));
    assert_eq!(Arc::strong_count(&buffer.map), 1);
    let surface = &mut state.surfaces[1];
    assert!(inline(&mut surface.rows, &buffer, &view, bounds).is_ok());

    poison(&buffer);
    restore(&buffer);
    assert!(inline(&mut surface.rows, &buffer, &view, bounds).is_err());
    let mut pixels = vec![19; WIDTH as usize * HEIGHT as usize * 4];
    assert!(!packed::copy_mapping(
        &view,
        &buffer.file,
        0,
        buffer.stride,
        WIDTH as usize * 4,
        &mut pixels,
    ));
    assert!(pixels.iter().all(|&byte| byte == 19));
    drop(view);

    let next = buffer.read_mapping().unwrap();
    assert!(matches!(next, Cow::Owned(_)));
    assert!(!Arc::ptr_eq(&next, &buffer.map));
    assert_eq!(
        inline(&mut surface.rows, &buffer, &next, bounds).unwrap(),
        Some(Vec::new()),
    );
    assert!(packed::copy_mapping(
        &next,
        &buffer.file,
        0,
        buffer.stride,
        WIDTH as usize * 4,
        &mut pixels,
    ));
    assert!(pixels.iter().all(|&byte| byte == 83));
    assert_poisoned(&buffer.map);
}

#[stilra_unit::test]
#[ignore = "requires native Vulkan external_semaphore_fd and texture readback"]
fn later_diff_commit_recovers_after_regrowth() {
    use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

    let device = Device::open(0).expect("native Vulkan recovery validation is required");
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, 1, 1).unwrap();
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = pool(&state);
    let bounds = Rect::new(0, 0, WIDTH, HEIGHT);
    let id = state.surfaces[1].id;
    let mut expected = vec![83; WIDTH as usize * HEIGHT as usize * 4];
    let mut uploads = canvas.uploads().unwrap();
    assert!(
        uploads
            .texture(id, WIDTH as u32, HEIGHT as u32, false)
            .unwrap()
    );
    uploads
        .write(
            id,
            Area {
                x: 0,
                y: 0,
                width: WIDTH as u32,
                height: HEIGHT as u32,
            },
            &expected,
            &[],
        )
        .unwrap();
    drop(uploads.paint().submit().unwrap());
    canvas.reap_completed().unwrap();
    state.render.gpu = Some(crate::gpu::Renderer::new(wm_gpu::Renderer::new(canvas)));
    let surface = &mut state.surfaces[1];
    surface.set_shm_image(bounds, &buffer);
    surface.mapped = true;
    surface.lazy = true;
    surface.damage.clear();
    surface.damage.add(bounds);
    inline(&mut surface.rows, &buffer, &buffer.map, bounds).unwrap();
    let epoch = surface.rows.epoch();
    let hashes = surface.rows.hashes().to_vec();

    poison(&buffer);
    restore(&buffer);
    assert!(state.commit_lazily(1, &buffer, bounds));
    assert!(state.surfaces[1].damage.is_empty());
    assert_eq!(state.surfaces[1].rows.epoch(), epoch.wrapping_add(1));
    assert_eq!(state.surfaces[1].rows.hashes(), hashes);
    assert_eq!(
        state.render.gpu.as_ref().unwrap().commit_extent(id),
        (0, None)
    );
    assert_eq!(
        &*state
            .render
            .gpu
            .as_mut()
            .unwrap()
            .read_pixels(id, expected.len())
            .unwrap(),
        &expected
    );

    let row = 57_usize;
    expected[row * WIDTH as usize * 4..(row + 1) * WIDTH as usize * 4].fill(61);
    buffer
        .file
        .write_all_at(&vec![61; WIDTH as usize * 4], (row * buffer.stride) as u64)
        .unwrap();
    state.surfaces[1].damage.add(bounds);
    assert!(state.commit_lazily(1, &buffer, bounds));
    assert_eq!(state.surfaces[1].rows.epoch(), epoch.wrapping_add(2));
    assert_eq!(
        state.surfaces[1].damage.iter().collect::<Vec<_>>(),
        [Rect::new(0, row as i32, WIDTH, 1)]
    );
    assert_eq!(
        &*state
            .render
            .gpu
            .as_mut()
            .unwrap()
            .read_pixels(id, expected.len())
            .unwrap(),
        &expected
    );
    assert_poisoned(&buffer.map);
}

#[stilra_unit::test]
fn full_copy_tracks_the_retained_image_across_viewport_changes() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = pool(&state);
    let surface = &mut state.surfaces[1];
    let size = (WIDTH, HEIGHT);
    assert!(needs_full_copy(surface, &buffer, size));
    surface.mapped = true;
    surface.scale = crate::scale::Scale::ONE;
    surface.set_shm_image(Rect::new(0, 0, WIDTH, HEIGHT), &buffer);
    surface.pixels = PixelStorage::new(WIDTH as usize * HEIGHT as usize * 4);
    assert!(!needs_full_copy(surface, &buffer, size));
    surface.scaling.current.source = Some([0., 0., 512., 384.]);
    state.show_buffer_image(1);
    let surface = &mut state.surfaces[1];
    assert_eq!(surface.image_h, 384);
    assert!(!needs_full_copy(surface, &buffer, size));
    // Removing the viewport with a new shorter buffer is a real resize.
    surface.scaling.pending.source = None;
    assert!(needs_full_copy(surface, &buffer, (WIDTH, 384)));
    assert!(!needs_full_copy(surface, &buffer, size));
    surface.pixels_lost = true;
    assert!(needs_full_copy(surface, &buffer, size));
    surface.pixels_lost = false;
    surface.alpha = !buffer.alpha;
    assert!(needs_full_copy(surface, &buffer, size));
    surface.alpha = buffer.alpha;
    surface.ten_bit = true;
    assert!(needs_full_copy(surface, &buffer, size));
}
