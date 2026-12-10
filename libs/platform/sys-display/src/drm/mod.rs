//! Linux DRM/KMS primary-node interface (x86_64).
use std::{
    fs::{File, OpenOptions},
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::Arc,
};

use stilra_sys::syscall::{O_NONBLOCK, check, io_none, io_read_write, io_write, ioctl};

/// drm/drm.h `DRM_IOCTL_BASE`: the ioctl type byte of every DRM request.
const DRM_IOCTL_BASE: u8 = b'd';

/// linux/major.h `DRM_MAJOR`: character device major of `/dev/dri/*` nodes.
const DRM_MAJOR: u64 = 226;

// drm/drm.h request numbers passed to `Card::rw`, which adds `_IOWR('d', nr, T)`.
const DRM_IOCTL_GET_CAP_NR: usize = 0x0c;
const DRM_IOCTL_WAIT_VBLANK_NR: usize = 0x3a;

// drm/drm.h complete requests whose payload is not a read-write struct.
const DRM_IOCTL_SET_CLIENT_CAP: usize = io_write(DRM_IOCTL_BASE, 0x0d, size_of::<Capability>());
const DRM_IOCTL_SET_MASTER: usize = io_none(DRM_IOCTL_BASE, 0x1e);
const DRM_IOCTL_DROP_MASTER: usize = io_none(DRM_IOCTL_BASE, 0x1f);

const _: () = {
    assert!(DRM_IOCTL_SET_CLIENT_CAP == 0x4010_640d);
    assert!(DRM_IOCTL_SET_MASTER == 0x641e);
    assert!(DRM_IOCTL_DROP_MASTER == 0x641f);
    // DRM_IOCTL_MODE_MAP_DUMB as `Card::rw` builds it from its 16-byte payload.
    assert!(io_read_write(DRM_IOCTL_BASE, 0xb3, 16) == 0xc010_64b3);
};

// drm/drm.h `DRM_CAP_*` (device capabilities) and `DRM_CLIENT_CAP_*` (opt-ins).
const DRM_CAP_TIMESTAMP_MONOTONIC: u64 = 6;
const DRM_CAP_CURSOR_WIDTH: u64 = 8;
const DRM_CAP_CURSOR_HEIGHT: u64 = 9;
const DRM_CLIENT_CAP_UNIVERSAL_PLANES: u64 = 2;
const DRM_CLIENT_CAP_ATOMIC: u64 = 3;
const DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE: u64 = 7;

// drm/drm.h `enum drm_vblank_seq_type` bits.
const DRM_VBLANK_RELATIVE: u32 = 0x0000_0001;
const DRM_VBLANK_EVENT: u32 = 0x0400_0000;
const DRM_VBLANK_HIGH_CRTC_SHIFT: u32 = 1;

/// Highest pipe index that fits `_DRM_VBLANK_HIGH_CRTC_MASK` (0x3e).
const MAX_VBLANK_PIPE: u32 = 31;

/// Largest array a KMS query may make us allocate, as a sanity bound on kernel counts.
const MAX_ARRAY_BYTES: usize = 64 * 1024 * 1024;

/// drm/drm.h, struct drm_set_client_cap; struct drm_get_cap has the same layout.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct Capability {
    capability: u64,
    value: u64,
}

/// Error for kernel replies or buffers whose counts, lengths or contents are inconsistent.
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid KMS data or length")
}

/// Allocate `n` default elements for a KMS count/fill query, rejecting absurd counts.
fn array<T: Default + Clone>(n: u32) -> io::Result<Vec<T>> {
    let n = n as usize;

    if n * size_of::<T>() > MAX_ARRAY_BYTES {
        return Err(invalid());
    }

    let mut buffer = Vec::new();
    buffer.try_reserve_exact(n).map_err(io::Error::other)?;
    buffer.resize(n, T::default());

    Ok(buffer)
}

/// Run a KMS count/fill query until every array it fills is large enough.
///
/// The kernel reports the real count of each array and copies at most the capacity we
/// offered. Counts may grow between calls during hotplug, so the whole query repeats with
/// arrays sized to the latest counts until one call fits, then each array is truncated to
/// its count. All buffers start empty, so the first call only asks for counts.
///
/// Arguments: the `Card`, the request number for `Card::rw`, the query struct binding,
/// then `count_field => pointer_field: buffer` for each array.
///
/// ```text
/// snapshot!(self, DRM_IOCTL_MODE_GETPLANERESOURCES_NR, query;
///     count_planes => plane_id_ptr: ids
/// );
/// ```
///
/// expands to:
///
/// ```text
/// loop {
///     query.count_planes = ids.len() as u32;
///     query.plane_id_ptr = ids.as_mut_ptr() as u64;
///     self.rw(DRM_IOCTL_MODE_GETPLANERESOURCES_NR, &mut query)?;
///     if (query.count_planes as usize <= ids.len()) {
///         ids.truncate(query.count_planes as usize);
///         break;
///     }
///     ids = array(query.count_planes)?;
/// }
/// ```
macro_rules! snapshot {
    (
        $card:expr, $number:expr, $query:ident;
        $($count:ident => $pointer:ident : $buffer:ident),+
    ) => {
        loop {
            $(
                $query.$count = $buffer.len() as u32;
                $query.$pointer = $buffer.as_mut_ptr() as u64;
            )+

            $card.rw($number, &mut $query)?;

            if $(($query.$count as usize <= $buffer.len()))&&+ {
                $(
                    $buffer.truncate($query.$count as usize);
                )+
                break;
            }

            $(
                $buffer = array($query.$count)?;
            )+
        }
    };
}

mod atomic;
mod events;
mod framebuffer;
mod hdr;
pub mod prime;
mod properties;
mod resources;
pub mod syncobj;

pub use atomic::*;
pub use events::*;
pub use framebuffer::*;
pub use hdr::*;
pub use properties::*;
pub use resources::*;

/// An open DRM device node. Clones share the open file description.
///
/// Client caps, DRM master and GEM handles belong to the file description, so every
/// clone sees them; `gem_handles` counts PRIME imports per handle across clones.
#[derive(Clone)]
pub struct Card {
    file: Arc<File>,
    gem_handles: prime::HandleMap,
}

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}

impl Card {
    pub fn open(path: impl AsRef<Path>, writable: bool) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(writable)
            .custom_flags(O_NONBLOCK)
            .open(path)?;
        Self::from_file(file)
    }

    /// Adopt a DRM file description leased by the session manager.
    pub fn from_file(file: File) -> io::Result<Self> {
        stilra_sys::inherit::nonblocking(&file)?;
        super::device::check_node(&file, DRM_MAJOR)?;

        Ok(Self {
            file: file.into(),
            gem_handles: Default::default(),
        })
    }

    /// Issue the complete ioctl `request` with `payload` as its argument.
    fn call<T>(&self, request: usize, payload: &mut T) -> io::Result<()> {
        // SAFETY: the fd is a live DRM node owned by `self`. Private call sites pair each
        // request with the UAPI struct it encodes, and `payload` is a live exclusive borrow
        // of it. Pointers nested in the struct refer to live buffers of the lengths set
        // next to them, which outlive this call.
        let result = unsafe { ioctl(self.file.as_raw_fd(), request, payload as *mut T) };
        check(result)?;

        Ok(())
    }

    /// Issue `_IOWR('d', number, T)`: the request size always matches the payload type.
    fn rw<T>(&self, number: usize, payload: &mut T) -> io::Result<()> {
        self.call(
            io_read_write(DRM_IOCTL_BASE, number, size_of::<T>()),
            payload,
        )
    }

    fn client_cap(&self, capability: u64) -> io::Result<()> {
        self.call(
            DRM_IOCTL_SET_CLIENT_CAP,
            &mut Capability {
                capability,
                value: 1,
            },
        )
    }

    /// DRM_IOCTL_WAIT_VBLANK with RELATIVE|EVENT queues a one-shot, without blocking.
    pub fn next_vblank(&self, pipe: u32, cookie: u64) -> io::Result<()> {
        if pipe > MAX_VBLANK_PIPE {
            return Err(invalid());
        }

        // Request and reply share a 24-byte LP64 union. Input is type, sequence and
        // signal cookie; a relative sequence of 1 means the next vblank.
        let sequence_type = DRM_VBLANK_RELATIVE | DRM_VBLANK_EVENT;
        let pipe_bits = pipe << DRM_VBLANK_HIGH_CRTC_SHIFT;
        let relative_sequence = 1u64;
        let mut request = [
            u64::from(sequence_type | pipe_bits) | (relative_sequence << 32),
            cookie,
            0,
        ];

        self.rw(DRM_IOCTL_WAIT_VBLANK_NR, &mut request)
    }

    fn capability(&self, capability: u64) -> io::Result<u64> {
        let mut cap = Capability {
            capability,
            value: 0,
        };

        self.rw(DRM_IOCTL_GET_CAP_NR, &mut cap)?;

        Ok(cap.value)
    }

    pub fn monotonic_timestamps(&self) -> io::Result<bool> {
        Ok(self.capability(DRM_CAP_TIMESTAMP_MONOTONIC)? != 0)
    }

    /// The cursor plane size the driver prefers, in pixels (width, height).
    pub fn cursor_size(&self) -> io::Result<(u64, u64)> {
        Ok((
            self.capability(DRM_CAP_CURSOR_WIDTH)?,
            self.capability(DRM_CAP_CURSOR_HEIGHT)?,
        ))
    }

    pub fn universal_planes(&self) -> io::Result<()> {
        self.client_cap(DRM_CLIENT_CAP_UNIVERSAL_PLANES)
    }

    pub fn atomic(&self) -> io::Result<()> {
        self.client_cap(DRM_CLIENT_CAP_ATOMIC)
    }

    pub fn color_pipeline(&self) -> io::Result<()> {
        self.client_cap(DRM_CLIENT_CAP_PLANE_COLOR_PIPELINE)
    }

    pub fn set_master(&self) -> io::Result<()> {
        self.call(DRM_IOCTL_SET_MASTER, &mut ())
    }

    pub fn drop_master(&self) -> io::Result<()> {
        self.call(DRM_IOCTL_DROP_MASTER, &mut ())
    }
}

/// Copy `N` bytes at `offset` out of an unaligned kernel record.
fn field<const N: usize>(bytes: &[u8], offset: usize) -> io::Result<[u8; N]> {
    bytes
        .get(offset..)
        .and_then(|tail| tail.get(..N))
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(invalid)
}

/// Read a native-endian `u32` at `offset` of an unaligned kernel record.
fn word(bytes: &[u8], offset: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(field(bytes, offset)?))
}
