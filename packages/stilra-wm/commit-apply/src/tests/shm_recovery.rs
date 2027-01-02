use std::{os::unix::fs::FileExt, rc::Rc};
use stilra_sys::memory::Mapping;
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::shm::Buffer;
use wm_buffer::shm::{packed, rows};
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_commit_pixels::lazy::renderer::GpuLazyRenderer;
use wm_commit_pixels::shm::{ShmStateOps as _, ShmSurfaceOps as _};
use wm_commit_pixels::shm_copy::pixel_copy::ShmCopyPixelCopyStateOps as _;
use wm_core_api::layout::Rect;
use wm_gpu_frame::direct::DirectPresent;
use wm_state::State;

mod viewport;

const WIDTH: i32 = 512;
const HEIGHT: i32 = 512;

fn inline(
    history: &mut rows::RowHistory,
    buffer: &Buffer,
    map: &Mapping,
    bounds: Rect,
) -> Result<Option<Vec<Rect>>, rows::Unreadable> {
    history.bands(rows::PendingRows::Inline, &[bounds], bounds, buffer, || {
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

#[test]
fn failed_full_image_worker_recovers_through_inline_buffer_import() {
    let (display, mut state, _client) = wm_testbed::cursor_state();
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
    state.shm.copies.wait(None);
    assert!(ticket.ready());
    assert!(state.shm.copies.failed(&ticket));
    assert_poisoned(&buffer.map);

    restore(buffer);
    state.shm.applying = Some((id, ticket));
    let attachment = DirectPresent::from_resource(&resource).unwrap();
    let copied = state.import_shm(1, &attachment, false);
    assert!(
        state.shm.applying.is_none(),
        "the real Inline fallback was not consumed"
    );
    assert_eq!(state.shm.copies.held(), 0);
    assert_poisoned(&buffer.map);
    assert!(
        copied,
        "Buffer fallback requires native process_vm copy permission"
    );
    assert_eq!(
        state.surfaces[1].image.pixels.len(),
        WIDTH as usize * HEIGHT as usize * 4
    );
    assert!(
        state.surfaces[1]
            .image
            .pixels
            .iter()
            .all(|&byte| byte == 83)
    );
}

#[test]
#[ignore = "requires native Vulkan external_semaphore_fd and texture readback"]
fn later_diff_commit_recovers_after_regrowth() {
    use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

    let device = Device::open(0).expect("native Vulkan recovery validation is required");
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let mut canvas = Canvas::new(graphics, 1, 1).unwrap();
    let (_display, mut state, _client) = wm_testbed::cursor_state();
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
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.reap_completed().unwrap();
    state.render.gpu = Some(wm_state::GpuRenderer::new(wm_gpu::Renderer::new(canvas)));
    let surface = &mut state.surfaces[1];
    surface.set_shm_image(bounds, &buffer);
    surface.mapped = true;
    surface.image.upload.lazy = true;
    surface.damage.clear();
    surface.damage.add(bounds);
    inline(&mut surface.image.upload.rows, &buffer, &buffer.map, bounds).unwrap();
    let epoch = surface.image.upload.rows.epoch();
    let hashes = surface.image.upload.rows.hashes().to_vec();

    poison(&buffer);
    restore(&buffer);
    assert!(state.commit_lazily(1, &buffer, bounds));
    assert!(state.surfaces[1].damage.is_empty());
    assert_eq!(
        state.surfaces[1].image.upload.rows.epoch(),
        epoch.wrapping_add(1)
    );
    assert_eq!(state.surfaces[1].image.upload.rows.hashes(), hashes);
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
    assert_eq!(
        state.surfaces[1].image.upload.rows.epoch(),
        epoch.wrapping_add(2)
    );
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
