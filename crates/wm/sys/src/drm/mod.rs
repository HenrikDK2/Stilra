//! Linux DRM/KMS primary-node interface (x86_64).
use std::{
    fs::{File, OpenOptions},
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

/// drm/drm.h, struct drm_set_client_cap.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct ClientCap {
    capability: u64,
    value: u64,
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid KMS data or length")
}

fn array<T: Default + Clone>(n: u32) -> io::Result<Vec<T>> {
    let n = n as usize;
    if n * size_of::<T>() > 64 * 1024 * 1024 {
        return Err(invalid());
    }
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(io::Error::other)?;
    v.resize(n, T::default());
    Ok(v)
}
// KMS count/fill queries may race hotplug. Repeat the entire snapshot if any array grew.
macro_rules! snapshot {
    ($dev:expr, $nr:expr, $q:ident; $($count:ident => $ptr:ident : $v:ident),+) => {
        loop {
            $(
                $q.$count = $v.len() as u32;
                $q.$ptr = $v.as_mut_ptr() as u64;
            )+
            $dev.rw($nr, &mut $q)?;
            if $(($q.$count as usize <= $v.len()))&&+ {
                $($v.truncate($q.$count as usize);)+
                break;
            }
            $($v = array($q.$count)?;)+
        }
    }
}

mod atomic;
mod events;
mod framebuffer;
mod hdr;
pub mod prime;
mod properties;
mod resources;

pub use atomic::*;
pub use events::*;
pub use framebuffer::*;
pub use hdr::*;
pub use properties::*;
pub use resources::*;
#[derive(Clone)]
pub struct Card(std::sync::Arc<File>, prime::HandleMap);
impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Card {
    pub fn open(path: impl AsRef<Path>, writable: bool) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(writable)
            .custom_flags(0o4000)
            .open(path)?;
        super::device::check_node(&file, 226)?;
        Ok(Self(file.into(), Default::default()))
    }

    fn call<T>(&self, request: usize, q: &mut T) -> io::Result<()> {
        // SAFETY: private call sites pair each ioctl with its UAPI type; nested pointers refer to live buffers of the supplied lengths.
        if unsafe { ioctl(self.0.as_raw_fd(), request, q as *mut T) } < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn rw<T>(&self, nr: usize, q: &mut T) -> io::Result<()> {
        self.call(0xc0006400 | (size_of::<T>() << 16) | nr, q)
    }

    fn client_cap(&self, capability: u64) -> io::Result<()> {
        self.call(
            0x4010640d,
            &mut ClientCap {
                capability,
                value: 1,
            },
        )
    }

    /// DRM_IOCTL_WAIT_VBLANK with RELATIVE|EVENT queues a one-shot, without blocking.
    pub fn next_vblank(&self, pipe: u32, cookie: u64) -> io::Result<()> {
        if pipe > 31 {
            return Err(invalid());
        }
        // Request and reply share a 24-byte LP64 union. Input is type, sequence and signal cookie.
        let mut request = [
            u64::from(0x04000001 | (pipe << 1)) | (1u64 << 32),
            cookie,
            0,
        ];
        self.rw(0x3a, &mut request)
    }

    pub fn monotonic_timestamps(&self) -> io::Result<bool> {
        let mut cap = ClientCap {
            capability: 6,
            value: 0,
        };
        self.rw(0x0c, &mut cap)?;
        Ok(cap.value != 0)
    }

    pub fn universal_planes(&self) -> io::Result<()> {
        self.client_cap(2)
    }

    pub fn atomic(&self) -> io::Result<()> {
        self.client_cap(3)
    }

    pub fn color_pipeline(&self) -> io::Result<()> {
        self.client_cap(7)
    }

    pub fn set_master(&self) -> io::Result<()> {
        self.call(0x641e, &mut ())
    }

    pub fn drop_master(&self) -> io::Result<()> {
        self.call(0x641f, &mut ())
    }
}

fn field<const N: usize>(b: &[u8], off: usize) -> io::Result<[u8; N]> {
    b.get(off..)
        .and_then(|s| s.get(..N))
        .and_then(|s| s.try_into().ok())
        .ok_or_else(invalid)
}

fn word(b: &[u8], off: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(field(b, off)?))
}
