//! Persistent `VkPipelineCache` for the pipelines built at startup: a restart reuses the
//! driver's compiled code. The cache is saved and freed before the first frame, so pipelines
//! built later (HDR, float blur) do not use it. The file lives under
//! `$XDG_CACHE_HOME/stilra/` (else `$HOME/.cache/stilra/`) and is trusted only
//! after the header matches this device, as the Vulkan spec requires.
use super::QuadPipelines;
use super::ffi::*;
use super::{Device, check};
use std::io::Read;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

/// `VkPipelineCacheHeaderVersionOne` size and version.
const HEADER_LENGTH: usize = 32;
const HEADER_VERSION_ONE: u32 = 1;

/// Larger files are not a cache this renderer wrote.
const MAX_BYTES: usize = 64 << 20;

/// The header bytes a cache of this device starts with.
fn header(vendor: u32, device: u32, uuid: &[u8; 16]) -> [u8; HEADER_LENGTH] {
    let mut bytes = [0; HEADER_LENGTH];
    bytes[0..4].copy_from_slice(&(HEADER_LENGTH as u32).to_ne_bytes());
    bytes[4..8].copy_from_slice(&HEADER_VERSION_ONE.to_ne_bytes());
    bytes[8..12].copy_from_slice(&vendor.to_ne_bytes());
    bytes[12..16].copy_from_slice(&device.to_ne_bytes());
    bytes[16..].copy_from_slice(uuid);
    bytes
}

/// Whether `data` is a cache of the device identified by the three ids.
pub fn valid(data: &[u8], vendor: u32, device: u32, uuid: &[u8; 16]) -> bool {
    valid_size(data.len()) && data[..HEADER_LENGTH] == header(vendor, device, uuid)
}

fn valid_size(size: usize) -> bool {
    (HEADER_LENGTH + 1..=MAX_BYTES).contains(&size)
}

fn read_cache(path: PathBuf) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let size = usize::try_from(metadata.len()).ok()?;
    if !metadata.is_file() || !valid_size(size) {
        return None;
    }

    let mut data = Vec::with_capacity(size);
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    valid_size(data.len()).then_some(data)
}

fn path(vendor: u32, device: u32) -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME").filter(|v| !v.is_empty())?).join(".cache"),
    };

    Some(
        base.join("stilra")
            .join(format!("pipelines-{vendor:08x}-{device:08x}.bin")),
    )
}

/// Ids of the device, from `vkGetPhysicalDeviceProperties2`.
fn identity(device: &Device) -> (u32, u32, [u8; 16]) {
    let mut props = PhysicalDeviceProperties2::default();

    // SAFETY: `physical` belongs to the device's instance; no extension chain.
    unsafe { (device.instance().functions().properties)(device.physical(), &mut props) };

    let p = &props.properties;
    (p.vendor_id, p.device_id, p.pipeline_cache_uuid)
}

impl QuadPipelines {
    /// Creates the cache, seeded from a valid file; null (no caching) on any failure.
    pub fn create_cache(&mut self) {
        // opt-switch: owner=lead since=2026-12-17 hw-only
        if !stilra_sys::opt!("vk-pipeline-cache") {
            return;
        }

        let (vendor, device, uuid) = identity(&self.device);
        let initial = path(vendor, device)
            .and_then(read_cache)
            .filter(|data| valid(data, vendor, device, &uuid));

        let info = PipelineCacheCreateInfo {
            initial_data_size: initial.as_ref().map_or(0, Vec::len),
            p_initial_data: initial.as_ref().map_or(null(), |data| data.as_ptr()),
            ..Default::default()
        };
        let mut handle = null_mut();

        // SAFETY: `info` and the seed data live through the call.
        let status = unsafe {
            (self.functions.create_cache)(self.device.device(), &info, null(), &mut handle)
        };

        if check(status, "vkCreatePipelineCache").is_ok() {
            self.cache = handle;
            self.cache_size = initial.map_or(0, |data| data.len());
            stilra_sys::opt_active!("vk-pipeline-cache");
        }
    }

    /// Writes the cache when pipelines were added since it was loaded or saved.
    /// The file is replaced atomically; failures only cost a cold start next time.
    pub fn save_cache(&mut self) {
        if self.cache.is_null() {
            return;
        }

        let mut size = 0usize;

        // SAFETY: a null data pointer asks only for the size.
        let status = unsafe {
            (self.functions.cache_data)(self.device.device(), self.cache, &mut size, null_mut())
        };

        if check(status, "vkGetPipelineCacheData").is_err()
            || !valid_size(size)
            || size == self.cache_size
        {
            return;
        }

        let mut data = vec![0u8; size];

        // SAFETY: `data` holds `size` bytes; the driver writes at most that many.
        let status = unsafe {
            (self.functions.cache_data)(
                self.device.device(),
                self.cache,
                &mut size,
                data.as_mut_ptr(),
            )
        };
        data.truncate(size);

        let (vendor, device, uuid) = identity(&self.device);

        if status != 0 || !valid(&data, vendor, device, &uuid) {
            return;
        }

        let Some(path) = path(vendor, device) else {
            return;
        };
        let temporary = path.with_extension(format!("tmp{}", std::process::id()));
        let written = path
            .parent()
            .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::write(&temporary, &data).is_ok()
            && std::fs::rename(&temporary, &path).is_ok();

        if written {
            self.cache_size = size;
        } else {
            if let Err(error) = std::fs::remove_file(&temporary)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("stilra: removing a partial pipeline cache failed: {error}");
            }
        }
    }

    /// Saves any newly compiled entries to disk and destroys the in-memory
    /// `VkPipelineCache` so RADV releases its shader cache blob.
    pub fn release_cache(&mut self) {
        if self.cache.is_null() {
            return;
        }

        self.save_cache();
        let cache = std::mem::replace(&mut self.cache, null_mut());

        // SAFETY: `cache` is a live pipeline cache of this device and no
        // pipeline creation is running concurrently.
        unsafe { (self.functions.destroy_cache)(self.device.device(), cache, null()) };
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn oversized_cache_is_refused_before_read() {
        use std::os::fd::AsRawFd;
        assert!(valid_size(MAX_BYTES));
        assert!(!valid_size(MAX_BYTES + 1));
        assert!(!valid_size(usize::MAX));
        let file = stilra_sys::memory::anonymous_file().unwrap();
        file.set_len(MAX_BYTES as u64 + 1).unwrap();
        assert!(read_cache(format!("/proc/self/fd/{}", file.as_raw_fd()).into()).is_none());
    }

    #[test]
    fn header_is_validated_against_the_device() {
        let uuid = [7; 16];
        let mut data = header(0x10de, 0x2204, &uuid).to_vec();
        data.extend_from_slice(&[1, 2, 3, 4]);

        assert!(valid(&data, 0x10de, 0x2204, &uuid));
        assert!(!valid(&data, 0x1002, 0x2204, &uuid), "vendor");
        assert!(!valid(&data, 0x10de, 0x2205, &uuid), "device");
        assert!(!valid(&data, 0x10de, 0x2204, &[8; 16]), "uuid");
        assert!(
            !valid(&data[..HEADER_LENGTH], 0x10de, 0x2204, &uuid),
            "no body"
        );
        assert!(!valid(&data[..10], 0x10de, 0x2204, &uuid), "truncated");

        data[4] = 2;
        assert!(!valid(&data, 0x10de, 0x2204, &uuid), "version");
    }

    #[test]
    fn static_pipelines_release_cache_and_lazy_pipelines_still_build() {
        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = QuadPipelines::new(std::rc::Rc::new(device)).unwrap();
        assert!(
            graphics.cache.is_null(),
            "in-memory VkPipelineCache must be destroyed after static pipelines build"
        );

        let shadow = graphics
            .output_pipeline(super::super::hdr_pipelines::OutputPipeline::Shadow)
            .unwrap();
        assert!(!shadow.is_null());
    }
}
