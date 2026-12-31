//! Asynchronous copies of dma-bufs to host memory: packed RGB, including modifier
//! metadata planes, and Y'CbCr planes stored one after another.
use super::{Device, Format, VK_SUCCESS, check, ffi::*, leak};
use std::io::{Error, Result};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, IntoRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::{Access, export_sync_file, import_sync_file};

mod constants;
use super::constants::*;
use constants::*;

mod host;
pub use host::HostBuffer;

mod memory;

mod planes;
mod storage;
use per_plane::PerPlane;
use storage::Storage;

#[cfg(any(test, feature = "flow-client"))]
pub mod producer;

#[doc(hidden)]
pub mod bench_api;

mod per_plane;
mod record;

mod sampled;
pub use sampled::{FOREIGN_FAMILY, SampledImage};

mod submit;
pub use submit::{PRODUCER_FENCE_WAIT_STAGE, import_wait};

/// Dimensions of an image in pixels.
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

/// One modifier memory plane. Packed RGB planes must describe the same dma-buf;
/// Y'CbCr planes may each have their own.
pub struct Plane<'a> {
    pub fd: BorrowedFd<'a>,
    pub offset: u64,
    pub stride: u32,
}

/// The dma-buf allocation to copy: its dimensions, format, modifier and planes.
pub struct DmabufSource<'a> {
    pub size: ImageSize,
    pub format: Format,
    pub modifier: u64,
    pub planes: &'a [Plane<'a>],
}

/// Keeps imported resources alive. Dropping pending work waits for its submission.
pub struct Copy {
    work: Work,
    /// sync_file signalled when the device finished writing the host buffer.
    completion: OwnedFd,
    /// Bytes per row of the tightly packed host copy.
    stride: usize,
    /// Initialized bytes in the host copy: `stride * height`.
    len: usize,
}

impl Copy {
    /// Device that owns this submission, including after the copier is replaced.
    pub fn device(&self) -> &Rc<Device> {
        &self.work.dev
    }

    /// Keep only the host destination for the next submission. Pending copies
    /// retain all resources until their fence completes.
    ///
    /// Only a fence the device reported signalled (`VK_SUCCESS`) frees the buffer: a
    /// signalled sync_file alone does not order the device's writes for the host. A
    /// pending, timed-out or lost submission returns `None` and drops `self`, whose
    /// `Drop` waits for the fence or leaks everything the device may still write.
    pub fn recycle(mut self) -> Option<HostBuffer> {
        if !matches!(self.work.fence_signalled(), Ok(true)) {
            return None;
        }

        Some(HostBuffer {
            device: self.work.dev.clone(),
            buffer: std::mem::replace(&mut self.work.buffer, null_mut()),
            memory: std::mem::replace(&mut self.work.buffer_mem, null_mut()),
            mapping: self.work.host.take(),
            destroy: self.work.functions.destroy_buffer,
            free: self.work.functions.free,
            len: self.len,
        })
    }

    /// Watch for readability with event::Poll.
    pub fn completion(&self) -> BorrowedFd<'_> {
        self.completion.as_fd()
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Returns None while pending. The device never writes the destination again.
    /// Readiness is the submission fence (`VK_SUCCESS`), not the exported sync_file:
    /// only a host fence wait makes the device's writes visible to the CPU.
    pub fn pixels(&self) -> Result<Option<&[u8]>> {
        Ok(self.work.fence_signalled()?.then(|| self.host_pixels()))
    }

    /// Blocks for the device's bounded fence wait. For synchronous dumps only.
    pub fn wait_pixels(&self) -> Result<&[u8]> {
        self.work.wait_for_host()?;
        Ok(self.host_pixels())
    }

    fn host_pixels(&self) -> &[u8] {
        let mapping = self
            .work
            .host
            .as_ref()
            .expect("a copy owns its host buffer");

        // SAFETY: the completed copy wrote `len` initialized bytes at `pixels`. The
        // mapping and the imported allocation live in `self.work` and outlive the borrow.
        unsafe { std::slice::from_raw_parts(mapping.pixels.cast(), self.len) }
    }
}

/// Vulkan objects of one copy or export submission.
///
/// Handles start null and are filled in step by step. `Drop` releases whatever
/// exists, after waiting for the fence when `pending` is set, so every partial
/// initialization and post-submit error path unwinds safely.
struct Work {
    dev: Rc<Device>,
    functions: CopyFns,
    /// Image bound to the imported or exported dma-buf memory.
    image: Handle,
    image_mem: Handle,
    /// Per-plane memory of a disjoint image, bound instead of `image_mem`.
    plane_mem: [Handle; 3],
    /// Transfer buffer bound to `host`.
    buffer: Handle,
    buffer_mem: Handle,
    /// Private anonymous pages imported as `buffer_mem`; outlives that allocation.
    host: Option<host::Mapping>,
    cmd: Handle,
    fence: Handle,
    /// One temporary semaphore per producer fence.
    incoming: [Handle; MAX_MODIFIER_PLANES],
    /// How many of `incoming` exist.
    waiting: usize,
    /// Exported as the completion sync_file.
    outgoing: Handle,
    /// Set once `fence` belongs to a queue submission.
    pending: bool,
}

impl Work {
    fn new(dev: &Rc<Device>) -> Result<Self> {
        if !dev.copy_supported {
            return Err(Error::other("external copy unsupported"));
        }

        Ok(Self {
            dev: Rc::clone(dev),
            functions: CopyFns::load(dev.instance.functions.device_proc, dev.device)?,
            image: null_mut(),
            image_mem: null_mut(),
            plane_mem: [null_mut(); 3],
            buffer: null_mut(),
            buffer_mem: null_mut(),
            host: None,
            cmd: null_mut(),
            fence: null_mut(),
            incoming: [null_mut(); MAX_MODIFIER_PLANES],
            waiting: 0,
            outgoing: null_mut(),
            pending: false,
        })
    }

    /// Reuse the host allocation of `previous` when it belongs to the same
    /// device and has `len` bytes; otherwise allocate a fresh transfer destination.
    fn adopt_host_buffer(&mut self, previous: Option<HostBuffer>, len: usize) -> Result<()> {
        let reusable = previous.filter(|old| Rc::ptr_eq(&self.dev, &old.device) && old.len == len);

        let Some(mut old) = reusable else {
            return self.host_buffer(len, VK_BUFFER_USAGE_TRANSFER_DST_BIT);
        };

        std::mem::swap(&mut self.buffer, &mut old.buffer);
        std::mem::swap(&mut self.buffer_mem, &mut old.memory);
        self.host = old.mapping.take();

        Ok(())
    }
}

/// First-plane row stride and total byte length of a tightly packed host copy.
struct HostLayout {
    stride: usize,
    len: usize,
}

impl HostLayout {
    fn new(size: &ImageSize, format: Format) -> Result<Self> {
        let invalid = || Error::other("invalid copy dimensions");
        let shapes = format.planes();
        let mut len: u64 = 0;

        // Subsampled planes need whole chroma samples.
        if (format == Format::YUYV && !size.width.is_multiple_of(2))
            || shapes.iter().any(|shape| {
                !size.width.is_multiple_of(shape.x_div) || !size.height.is_multiple_of(shape.y_div)
            })
        {
            return Err(invalid());
        }

        for shape in shapes {
            let bytes = shape
                .row_bytes(size.width)
                .checked_mul(u64::from(shape.rows(size.height)))
                .ok_or_else(invalid)?;
            len = len.checked_add(bytes).ok_or_else(invalid)?;
        }

        let len = usize::try_from(len)
            .ok()
            .filter(|n| *n > 0 && *n <= isize::MAX as usize)
            .ok_or_else(invalid)?;
        let stride = shapes[0].row_bytes(size.width) as usize;

        Ok(Self { stride, len })
    }
}

/// dma-buf copies on a [`Device`].
pub trait DmabufCopy {
    /// Import the planes of one allocation and publish an implicit read fence.
    fn copy_dmabuf(
        self: &Rc<Self>,
        width: u32,
        height: u32,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
    ) -> Result<Copy>;

    /// Reuse a completed copy's host allocation when the device and byte count match.
    /// Without `wait_for_writes` the submission does not wait for the producer's fence
    /// (one that never signals).
    fn copy_dmabuf_reusing(
        self: &Rc<Self>,
        source: DmabufSource<'_>,
        previous: Option<HostBuffer>,
        wait_for_writes: bool,
    ) -> Result<Copy>;
}

impl DmabufCopy for Device {
    fn copy_dmabuf(
        self: &Rc<Self>,
        width: u32,
        height: u32,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
    ) -> Result<Copy> {
        self.copy_dmabuf_reusing(
            DmabufSource {
                size: ImageSize { width, height },
                format,
                modifier,
                planes,
            },
            None,
            true,
        )
    }

    fn copy_dmabuf_reusing(
        self: &Rc<Self>,
        source: DmabufSource<'_>,
        previous: Option<HostBuffer>,
        wait_for_writes: bool,
    ) -> Result<Copy> {
        let DmabufSource {
            size,
            format,
            modifier,
            planes,
        } = source;
        let HostLayout { stride, len } = HostLayout::new(&size, format)?;

        let mut work = Work::new(self)?;
        let storage = work.import_image(
            &size,
            format,
            modifier,
            planes,
            VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
        )?;
        let mut waits = PerPlane::default();
        for fence in storage.waits(wait_for_writes) {
            waits.push(fence?)?;
        }
        work.adopt_host_buffer(previous, len)?;

        work.begin()?;
        work.record_copy(&planes::copy_regions(format, &size));
        let completion = work.submit(waits)?;

        // Readers of the dma-buf now see this copy as an implicit read fence.
        storage.publish(completion.as_fd())?;

        Ok(Copy {
            work,
            completion,
            stride,
            len,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn unsignalled_fence_blocks_pixels_and_recycle_even_when_sync_file_is_readable() {
        let device = match Device::open(0) {
            Ok(device) => Rc::new(device),
            Err(error) => {
                eprintln!("skipped: no Vulkan device: {error}");
                return;
            }
        };

        let functions = match CopyFns::load(device.instance.functions.device_proc, device.device) {
            Ok(functions) => functions,
            Err(error) => {
                eprintln!("skipped: external copy functions unavailable: {error}");
                return;
            }
        };
        let mut work = Work {
            dev: Rc::clone(&device),
            functions,
            image: null_mut(),
            image_mem: null_mut(),
            plane_mem: [null_mut(); 3],
            buffer: null_mut(),
            buffer_mem: null_mut(),
            host: Some(host::Mapping::new(64, 4096, 4096).unwrap()),
            cmd: null_mut(),
            fence: null_mut(),
            incoming: [null_mut(); MAX_MODIFIER_PLANES],
            waiting: 0,
            outgoing: null_mut(),
            pending: false,
        };
        work.create_completion_objects().unwrap();
        // Fence was created unsignalled; mark pending as if submitted to the queue.
        work.pending = true;

        // A readable completion fd simulates a sync_file that signalled before the
        // host fence wait made device writes visible.
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(&[1]).unwrap();
        let copy = Copy {
            work,
            completion: OwnedFd::from(reader),
            stride: 16,
            len: 64,
        };

        assert!(
            stilra_sys_dmabuf::dmabuf::sync_file_ready(copy.completion()).unwrap(),
            "test fixture requires a POLLIN-ready completion fd"
        );
        assert!(
            copy.pixels().unwrap().is_none(),
            "pixels() exposed host buffer while submission fence is unsignalled"
        );

        // Shrink the fence wait bound so Work::drop inside recycle() times out in 20 ms
        // and leaks rather than blocking for 2 s.
        device.wedged.record(super::super::VK_TIMEOUT);
        assert!(
            copy.wait_pixels().is_err(),
            "a synchronous read must wait on the host fence"
        );
        assert!(
            copy.recycle().is_none(),
            "recycle() returned host buffer while submission fence is unsignalled"
        );
    }
}
