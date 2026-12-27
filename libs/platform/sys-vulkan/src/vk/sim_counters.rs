//! Deterministic per-frame GPU work counters. On lavapipe they are *simulated*: exact counts
//! of recorded work, never owner-hardware evidence. `instrument` wraps the renderer's command
//! entry points once; `take` returns the work since its last call (one frame for the wm).
//!
//! Shaded pixels: each draw adds `min(viewport, scissor)` area, both defaulting to the pass's
//! render area, so a full-screen draw counts width*height. Copy bytes are image-region texels
//! at 4 bytes (every upload path is 8-bit RGBA/BGRA), so HDR readbacks are a lower bound.

use super::{
    BufferImageCopy, GraphicsFns, Handle, ImageMemoryBarrier, MemoryBarrier, Rect2D,
    RenderPassBeginInfo, Viewport, WriteDescriptorSet,
};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

const TEXEL_BYTES: u64 = 4;

#[derive(Clone, Copy)]
#[repr(usize)]
enum Counter {
    Passes,
    Draws,
    PipelineBinds,
    Barriers,
    Transitions,
    DescriptorUpdates,
    UploadBytes,
    CopyBytes,
    ShmImportBytes,
    ShadedPx,
    RenderCpuNs,
}

const COUNTERS: usize = Counter::RenderCpuNs as usize + 1;
/// These only grow, so a bench reads them beside a compositor that takes every frame.
static SUMS: [AtomicU64; COUNTERS] = [const { AtomicU64::new(0) }; COUNTERS];
/// The sums at the last [`take`].
#[cfg(not(test))]
static TAKEN: [AtomicU64; COUNTERS] = [const { AtomicU64::new(0) }; COUNTERS];

/// Work recorded since the previous [`take`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub passes: u64,
    pub draws: u64,
    pub pipeline_binds: u64,
    /// `vkCmdPipelineBarrier` calls.
    pub barriers: u64,
    /// Image barriers that change layout.
    pub transitions: u64,
    pub descriptor_updates: u64,
    /// Buffer-to-image copy bytes (commits, SHM, host pages).
    pub upload_bytes: u64,
    /// Image-to-buffer copy bytes (readbacks, captures, mirrors).
    pub copy_bytes: u64,
    /// Client pages imported as GPU buffers (zero-copy), by allocation size.
    pub shm_import_bytes: u64,
    pub shaded_px: u64,
    /// Time inside `vkQueueSubmit`; on lavapipe this is the CPU render cost (secondary signal).
    pub render_cpu_ns: u64,
}

fn add(counter: Counter, amount: u64) {
    SUMS[counter as usize].fetch_add(amount, Relaxed);
    #[cfg(test)]
    fixtures::add(counter, amount);
}

/// A client buffer of `bytes` was imported as GPU memory.
pub(super) fn shm_import(bytes: u64) {
    add(Counter::ShmImportBytes, bytes);
}

/// Nanoseconds spent submitting one batch of recorded work.
pub(super) fn render_cpu(ns: u64) {
    add(Counter::RenderCpuNs, ns);
}

/// Work since the last call.
pub fn take() -> Frame {
    #[cfg(test)]
    let sum = fixtures::take;
    #[cfg(not(test))]
    let sum = |counter: Counter| {
        let sum = SUMS[counter as usize].load(Relaxed);
        sum.wrapping_sub(TAKEN[counter as usize].swap(sum, Relaxed))
    };

    Frame {
        passes: sum(Counter::Passes),
        draws: sum(Counter::Draws),
        pipeline_binds: sum(Counter::PipelineBinds),
        barriers: sum(Counter::Barriers),
        transitions: sum(Counter::Transitions),
        descriptor_updates: sum(Counter::DescriptorUpdates),
        upload_bytes: sum(Counter::UploadBytes),
        copy_bytes: sum(Counter::CopyBytes),
        shm_import_bytes: sum(Counter::ShmImportBytes),
        shaded_px: sum(Counter::ShadedPx),
        render_cpu_ns: sum(Counter::RenderCpuNs),
    }
}

/// Counter names in `totals` order; the `--counters` metric names of render benches.
pub const NAMES: [&str; COUNTERS] = [
    "gpu.sim.passes",
    "gpu.sim.draws",
    "gpu.sim.pipeline_binds",
    "gpu.sim.barriers",
    "gpu.sim.transitions",
    "gpu.sim.descriptor_updates",
    "gpu.sim.upload_bytes",
    "gpu.sim.copy_bytes",
    "gpu.sim.shm_import_bytes",
    "gpu.sim.shaded_px",
    "gpu.sim.render_cpu_ns",
];

fn totals(out: &mut [u64]) {
    for (slot, sum) in out.iter_mut().zip(&SUMS) {
        *slot = sum.load(Relaxed);
    }
}

/// Report these counters per iteration under `bench --counters`. Call once at bench start.
pub fn register_bench() {
    stilra_sys::bench_host::register_extra(&NAMES, totals);
}

thread_local! {
    /// Viewport and scissor areas of the pass being recorded on this thread.
    static AREAS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn area(rect: &Rect2D) -> u64 {
    u64::from(rect.extent.width) * u64::from(rect.extent.height)
}

fn texels(copies: *const BufferImageCopy, count: u32) -> u64 {
    if count == 0 {
        return 0;
    }

    // SAFETY: the caller of the wrapped command passes `count` valid regions.
    let copies = unsafe { std::slice::from_raw_parts(copies, count as usize) };

    copies
        .iter()
        .map(|copy| {
            let extent = &copy.image_extent;
            u64::from(extent.width) * u64::from(extent.height) * u64::from(extent.depth)
        })
        .sum::<u64>()
        * TEXEL_BYTES
}

type Begin = unsafe extern "system" fn(Handle, *const RenderPassBeginInfo, u32);
type Bind = unsafe extern "system" fn(Handle, u32, Handle);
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
type Upload = unsafe extern "system" fn(Handle, Handle, Handle, u32, u32, *const BufferImageCopy);
type Download = unsafe extern "system" fn(Handle, Handle, u32, Handle, u32, *const BufferImageCopy);
type Draw = unsafe extern "system" fn(Handle, u32, u32, u32, u32);
type Update =
    unsafe extern "system" fn(Handle, u32, *const WriteDescriptorSet, u32, *const std::ffi::c_void);
type SetViewport = unsafe extern "system" fn(Handle, u32, u32, *const Viewport);
type SetScissor = unsafe extern "system" fn(Handle, u32, u32, *const Rect2D);

/// The loader's entry points, as addresses, in `instrument` order.
#[cfg(not(test))]
static REAL: [AtomicUsize; 9] = [const { AtomicUsize::new(0) }; 9];

#[inline]
fn with_slot<T>(slot: usize, run: impl FnOnce(&AtomicUsize) -> T) -> T {
    #[cfg(test)]
    {
        fixtures::REAL.with(|entries| run(&entries[slot]))
    }
    #[cfg(not(test))]
    {
        run(&REAL[slot])
    }
}

fn real<F: Copy>(slot: usize) -> F {
    let address = with_slot(slot, |entry| entry.load(Relaxed));

    // SAFETY: `install` stored a function pointer of type `F` in this slot before it
    // handed out the matching hook, and fn pointers are address-sized.
    unsafe { std::mem::transmute_copy(&address) }
}

unsafe extern "system" fn begin(command: Handle, info: *const RenderPassBeginInfo, flags: u32) {
    // SAFETY: Vulkan requires a valid begin-info.
    let pixels = area(&unsafe { &*info }.render_area);
    add(Counter::Passes, 1);
    AREAS.set((pixels, pixels));
    // SAFETY: forwards the caller's arguments to the loader entry point.
    unsafe { real::<Begin>(0)(command, info, flags) }
}

unsafe extern "system" fn bind(command: Handle, point: u32, pipeline: Handle) {
    add(Counter::PipelineBinds, 1);
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<Bind>(1)(command, point, pipeline) }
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
    add(Counter::Barriers, 1);

    if image_count != 0 {
        // SAFETY: `image_count` valid barriers per the Vulkan contract.
        let images = unsafe { std::slice::from_raw_parts(images, image_count as usize) };
        #[cfg(test)]
        for barrier in images {
            if barrier.old_layout == super::constants::VK_IMAGE_LAYOUT_UNDEFINED
                && barrier.new_layout == super::constants::VK_IMAGE_LAYOUT_GENERAL
            {
                fixtures::IMAGE_EVENTS
                    .with_borrow_mut(|events| events.push((barrier.image, "initialize")));
            }

            if barrier.dst_queue_family_index == super::constants::VK_QUEUE_FAMILY_FOREIGN_EXT {
                fixtures::IMAGE_EVENTS
                    .with_borrow_mut(|events| events.push((barrier.image, "release")));
            }
        }
        let changes = images.iter().filter(|b| b.old_layout != b.new_layout);
        add(Counter::Transitions, changes.count() as u64);
    }

    // SAFETY: forwards the caller's arguments.
    unsafe {
        real::<Barrier>(2)(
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

unsafe extern "system" fn upload(
    command: Handle,
    buffer: Handle,
    image: Handle,
    layout: u32,
    count: u32,
    copies: *const BufferImageCopy,
) {
    add(Counter::UploadBytes, texels(copies, count));
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<Upload>(3)(command, buffer, image, layout, count, copies) }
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
    #[cfg(test)]
    fixtures::IMAGE_EVENTS.with_borrow_mut(|events| events.push((image, "download")));
    add(Counter::CopyBytes, texels(copies, count));
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<Download>(4)(command, image, layout, buffer, count, copies) }
}

unsafe extern "system" fn draw(command: Handle, vertices: u32, instances: u32, v0: u32, i0: u32) {
    let (viewport, scissor) = AREAS.get();
    add(Counter::Draws, 1);
    add(Counter::ShadedPx, viewport.min(scissor));
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<Draw>(5)(command, vertices, instances, v0, i0) }
}

unsafe extern "system" fn update(
    device: Handle,
    writes: u32,
    write: *const WriteDescriptorSet,
    copies: u32,
    copy: *const std::ffi::c_void,
) {
    add(
        Counter::DescriptorUpdates,
        u64::from(writes) + u64::from(copies),
    );
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<Update>(6)(device, writes, write, copies, copy) }
}

unsafe extern "system" fn viewport(
    command: Handle,
    first: u32,
    count: u32,
    viewports: *const Viewport,
) {
    if first == 0 && count != 0 {
        // SAFETY: `count` valid viewports.
        let viewport = unsafe { &*viewports };
        AREAS.set(((viewport.width * viewport.height) as u64, AREAS.get().1));
    }
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<SetViewport>(7)(command, first, count, viewports) }
}

unsafe extern "system" fn scissor(command: Handle, first: u32, count: u32, rect: *const Rect2D) {
    if first == 0 && count != 0 {
        // SAFETY: `count` valid rectangles.
        AREAS.set((AREAS.get().0, area(unsafe { &*rect })));
    }
    // SAFETY: forwards the caller's arguments.
    unsafe { real::<SetScissor>(8)(command, first, count, rect) }
}

/// Points `field` at `hook` when every table in the process shares one driver entry point;
/// a second driver's commands stay uncounted rather than misrouted.
fn install<F: Copy>(slot: usize, field: &mut F, hook: F) {
    // SAFETY: fn pointers are address-sized.
    let address: usize = unsafe { std::mem::transmute_copy(field) };

    if with_slot(slot, |entry| {
        entry
            .compare_exchange(0, address, Relaxed, Relaxed)
            .map_or_else(|known| known == address, |_| true)
    }) {
        *field = hook;
    }
}

/// Count every command the renderer records through `functions`.
pub(super) fn instrument(functions: &mut GraphicsFns) {
    install(0, &mut functions.begin_pass, begin);
    install(1, &mut functions.bind_pipeline, bind);
    install(2, &mut functions.barrier, barrier);
    install(3, &mut functions.upload, upload);
    install(4, &mut functions.download, download);
    install(5, &mut functions.draw, draw);
    install(6, &mut functions.update_set, update);
    install(7, &mut functions.viewport, viewport);
    install(8, &mut functions.scissor, scissor);
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
pub(super) use fixtures::image_events;
