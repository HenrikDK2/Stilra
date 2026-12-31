//! Recording and failure injection for unit tests, layered over the Vulkan function tables of
//! the graphics one test owns. Only the unit test build compiles it (`vk/mod.rs`). State is
//! per thread, so
//! tests running side by side see their own commands.

use crate::vk::{Device, QuadPipelines};
use std::cell::{Cell, RefCell};
use stilra_sys_vulkan_ffi::constants;
use stilra_sys_vulkan_ffi::ffi::{
    BufferCreateInfo, BufferImageCopy, Handle, ImageMemoryBarrier, MemoryBarrier,
    SemaphoreGetFdInfoKHR, WriteDescriptorSet,
};
use stilra_sys_vulkan_ffi::result::VK_TIMEOUT;

/// `VK_ERROR_OUT_OF_HOST_MEMORY` from vulkan_core.h: the injected failure.
const OUT_OF_HOST_MEMORY: i32 = -1;

type CreateBuffer = unsafe extern "system" fn(
    Handle,
    *const BufferCreateInfo,
    *const std::ffi::c_void,
    *mut Handle,
) -> i32;
type Export = unsafe extern "system" fn(Handle, *const SemaphoreGetFdInfoKHR, *mut i32) -> i32;
type Wait = unsafe extern "system" fn(Handle, u32, *const Handle, u32, u64) -> i32;
type Bind = unsafe extern "system" fn(Handle, u32, Handle);
type Draw = unsafe extern "system" fn(Handle, u32, u32, u32, u32);
type Update =
    unsafe extern "system" fn(Handle, u32, *const WriteDescriptorSet, u32, *const std::ffi::c_void);
type Barrier = unsafe extern "system" fn(
    Handle,
    u32,
    u32,
    u32,
    u32,
    *const MemoryBarrier,
    u32,
    *const std::ffi::c_void,
    u32,
    *const ImageMemoryBarrier,
);
type Download = unsafe extern "system" fn(Handle, Handle, u32, Handle, u32, *const BufferImageCopy);

/// Commands recorded on this thread since the last [`take`].
#[derive(Clone, Copy, Default)]
pub struct Recorded {
    pub pipeline_binds: u64,
    pub draws: u64,
    pub descriptor_updates: u64,
}

thread_local! {
    static EXPORT: Cell<Option<Export>> = const { Cell::new(None) };
    static WAIT: Cell<Option<Wait>> = const { Cell::new(None) };
    static BIND: Cell<Option<Bind>> = const { Cell::new(None) };
    static DRAW: Cell<Option<Draw>> = const { Cell::new(None) };
    static UPDATE: Cell<Option<Update>> = const { Cell::new(None) };
    static BARRIER: Cell<Option<Barrier>> = const { Cell::new(None) };
    static DOWNLOAD: Cell<Option<Download>> = const { Cell::new(None) };
    static CREATE_BUFFER: Cell<Option<CreateBuffer>> = const { Cell::new(None) };
    static FAIL_IMPORT: Cell<bool> = const { Cell::new(false) };
    static FAIL_EXPORT: Cell<bool> = const { Cell::new(false) };
    static FAIL_WAIT: Cell<bool> = const { Cell::new(false) };
    static RECORDED: Cell<Recorded> = Cell::default();
    static EVENTS: RefCell<Vec<(Handle, &'static str)>> = const { RefCell::new(Vec::new()) };
}

/// The entry point a hook replaced.
fn real<F: Copy>(slot: &'static std::thread::LocalKey<Cell<Option<F>>>) -> F {
    slot.get().expect("the hook was installed on this thread")
}

/// Keeps `field` as the entry point behind `hook` and puts `hook` in its place.
fn install<F: Copy>(slot: &'static std::thread::LocalKey<Cell<Option<F>>>, field: &mut F, hook: F) {
    slot.set(Some(*field));
    *field = hook;
}

/// Before the device is shared: lets a test fail its sync_file exports.
pub fn hook_device(device: &mut Device) {
    // SAFETY: the hook forwards to the entry point it replaces.
    install(
        &EXPORT,
        unsafe { &mut device.functions_mut().export },
        export,
    );
}

/// Before the pipelines are shared: records their commands and lets a test time out a wait.
pub fn hook_pipelines(graphics: &mut QuadPipelines) {
    // SAFETY: every hook forwards to the entry point it replaces.
    let functions = unsafe { graphics.functions_mut() };
    install(&WAIT, &mut functions.wait, wait);
    install(&CREATE_BUFFER, &mut functions.create_buffer, create_buffer);
    install(&BIND, &mut functions.bind_pipeline, bind);
    install(&DRAW, &mut functions.draw, draw);
    install(&UPDATE, &mut functions.update_set, update);
    install(&BARRIER, &mut functions.barrier, barrier);
    install(&DOWNLOAD, &mut functions.download, download);
}

/// The next sync_file export on this thread fails.
pub fn fail_next_export() {
    FAIL_EXPORT.set(true);
}

/// The next fence wait of the pipelines on this thread reports `VK_TIMEOUT`.
pub fn fail_next_wait() {
    FAIL_WAIT.set(true);
}

/// The next buffer the pipelines create on this thread fails, as a refused import does.
pub fn fail_next_buffer() {
    FAIL_IMPORT.set(true);
}

pub fn take() -> Recorded {
    RECORDED.take()
}

/// Image initializations, releases to a foreign queue and downloads since the last call.
pub fn image_events() -> Vec<(Handle, &'static str)> {
    EVENTS.take()
}

fn record(count: impl FnOnce(&mut Recorded)) {
    let mut recorded = RECORDED.get();
    count(&mut recorded);
    RECORDED.set(recorded);
}

fn event(image: Handle, name: &'static str) {
    EVENTS.with_borrow_mut(|events| events.push((image, name)));
}

unsafe extern "system" fn export(
    device: Handle,
    info: *const SemaphoreGetFdInfoKHR,
    fd: *mut i32,
) -> i32 {
    if FAIL_EXPORT.take() {
        return OUT_OF_HOST_MEMORY;
    }

    // SAFETY: forwards the caller's arguments.
    unsafe { real(&EXPORT)(device, info, fd) }
}

unsafe extern "system" fn wait(
    device: Handle,
    count: u32,
    fences: *const Handle,
    all: u32,
    timeout: u64,
) -> i32 {
    if FAIL_WAIT.take() {
        return VK_TIMEOUT;
    }

    // SAFETY: forwards the caller's arguments.
    unsafe { real(&WAIT)(device, count, fences, all, timeout) }
}

unsafe extern "system" fn create_buffer(
    device: Handle,
    info: *const BufferCreateInfo,
    allocator: *const std::ffi::c_void,
    buffer: *mut Handle,
) -> i32 {
    if FAIL_IMPORT.take() {
        return OUT_OF_HOST_MEMORY;
    }

    // SAFETY: forwards the caller's arguments.
    unsafe { real(&CREATE_BUFFER)(device, info, allocator, buffer) }
}

unsafe extern "system" fn bind(command: Handle, point: u32, pipeline: Handle) {
    record(|recorded| recorded.pipeline_binds += 1);
    // SAFETY: forwards the caller's arguments.
    unsafe { real(&BIND)(command, point, pipeline) }
}

unsafe extern "system" fn draw(command: Handle, vertices: u32, instances: u32, v0: u32, i0: u32) {
    record(|recorded| recorded.draws += 1);
    // SAFETY: forwards the caller's arguments.
    unsafe { real(&DRAW)(command, vertices, instances, v0, i0) }
}

unsafe extern "system" fn update(
    device: Handle,
    writes: u32,
    write: *const WriteDescriptorSet,
    copies: u32,
    copy: *const std::ffi::c_void,
) {
    record(|recorded| recorded.descriptor_updates += u64::from(writes) + u64::from(copies));
    // SAFETY: forwards the caller's arguments.
    unsafe { real(&UPDATE)(device, writes, write, copies, copy) }
}

unsafe extern "system" fn barrier(
    command: Handle,
    source: u32,
    destination: u32,
    dependency: u32,
    memory_count: u32,
    memory: *const MemoryBarrier,
    buffer_count: u32,
    buffers: *const std::ffi::c_void,
    image_count: u32,
    images: *const ImageMemoryBarrier,
) {
    if image_count != 0 {
        // SAFETY: `image_count` valid barriers per the Vulkan contract.
        for barrier in unsafe { std::slice::from_raw_parts(images, image_count as usize) } {
            if barrier.old_layout == constants::VK_IMAGE_LAYOUT_UNDEFINED
                && barrier.new_layout == constants::VK_IMAGE_LAYOUT_GENERAL
            {
                event(barrier.image, "initialize");
            }

            if barrier.dst_queue_family_index == constants::VK_QUEUE_FAMILY_FOREIGN_EXT {
                event(barrier.image, "release");
            }
        }
    }

    // SAFETY: forwards the caller's arguments.
    unsafe {
        real(&BARRIER)(
            command,
            source,
            destination,
            dependency,
            memory_count,
            memory,
            buffer_count,
            buffers,
            image_count,
            images,
        );
    }
}

/// `vkCmdCopyImageToBuffer`: image first, then buffer.
unsafe extern "system" fn download(
    command: Handle,
    image: Handle,
    layout: u32,
    buffer: Handle,
    count: u32,
    copies: *const BufferImageCopy,
) {
    event(image, "download");
    // SAFETY: forwards the caller's arguments.
    unsafe { real(&DOWNLOAD)(command, image, layout, buffer, count, copies) }
}

#[test]
fn an_armed_failure_hits_once_and_then_reaches_the_driver() {
    unsafe extern "system" fn driver_wait(
        _: Handle,
        _: u32,
        _: *const Handle,
        _: u32,
        _: u64,
    ) -> i32 {
        0
    }

    let mut entry: Wait = driver_wait;
    install(&WAIT, &mut entry, wait);
    fail_next_wait();

    // SAFETY: the fake driver reads none of its arguments.
    let codes = [(); 2].map(|()| unsafe { entry(std::ptr::null_mut(), 0, std::ptr::null(), 1, 0) });
    assert_eq!(codes, [VK_TIMEOUT, 0]);
}
