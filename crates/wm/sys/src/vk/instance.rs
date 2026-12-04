use super::ffi::*;
use super::loader::Library;
use super::{DevT, check};
use std::ffi::CStr;
use std::io::{Error, Result};
use std::ptr::{from_mut, null, null_mut};

pub(super) const REQUIRED: [&CStr; 4] = [
    c"VK_KHR_external_memory_fd",
    c"VK_EXT_external_memory_dma_buf",
    c"VK_EXT_image_drm_format_modifier",
    c"VK_KHR_external_semaphore_fd",
];
pub(super) const COPY_EXTENSIONS: [&CStr; 2] = [
    c"VK_EXT_queue_family_foreign",
    c"VK_EXT_external_memory_host",
];
const API_1_2: u32 = (1 << 22) | (2 << 12);
pub(super) struct Instance {
    _lib: Library,
    handle: Handle,
    pub f: InstanceFns,
}

pub(super) struct Pick {
    pub copy_supported: bool,
    pub physical: Handle,
    pub family: u32,
    pub name: String,
    pub driver: String,
}

fn list<T: Default + Clone>(mut get: impl FnMut(*mut u32, *mut T) -> i32) -> Result<Vec<T>> {
    loop {
        let mut count = 0;
        check(get(&mut count, null_mut()), "Vulkan enumeration count")?;
        let mut items = vec![T::default(); count as usize];
        if count == 0 {
            return Ok(items);
        }
        let result = get(&mut count, items.as_mut_ptr());
        if result == 5 {
            continue;
        } // VK_INCOMPLETE
        check(result, "Vulkan enumeration")?;
        items.truncate(count as usize);
        return Ok(items);
    }
}

fn string(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.split(|b| *b == 0).next().unwrap_or_default()).into_owned()
}

impl Instance {
    pub fn open() -> Result<Self> {
        let (lib, get) = Library::open()?;
        let global = Global::load(get, null_mut())?;
        let app = ApplicationInfo {
            api_version: API_1_2,
            ..Default::default()
        };
        let info = InstanceCreateInfo {
            p_application_info: &app,
            ..Default::default()
        };
        let mut handle = null_mut();
        // SAFETY: Vulkan 1.2, valid creation chain, no layers or WSI, default allocator.
        unsafe {
            check(
                (global.create)(&info, null(), &mut handle),
                "vkCreateInstance",
            )?;
        }
        let destructor = InstanceDestroy::load(get, handle)?;
        let f = InstanceFns::load(get, handle).inspect_err(|_| {
            // SAFETY: live instance with no logical devices.
            unsafe { (destructor.destroy)(handle, null()) }
        })?;
        Ok(Self {
            _lib: lib,
            handle,
            f,
        })
    }

    pub fn pick(&self, node: DevT) -> Result<Pick> {
        // SAFETY: list supplies either null or space for count handles.
        let devices = list(|n, p| unsafe { (self.f.enumerate)(self.handle, n, p) })?;
        for physical in devices {
            // SAFETY: physical belongs to instance; list sizes both calls, null layer selects driver.
            let extensions = list(|n, p| unsafe { (self.f.extensions)(physical, null(), n, p) })?;
            let supports = |name: &CStr| {
                extensions
                    .iter()
                    .any(|e| CStr::from_bytes_until_nul(&e.extension_name) == Ok(name))
            };
            if !REQUIRED.iter().all(|e| supports(e)) {
                continue;
            }
            let mut drm = PhysicalDeviceDrmPropertiesEXT::default();
            let mut driver = PhysicalDeviceDriverProperties::default();
            let mut props = PhysicalDeviceProperties2::default();
            // SAFETY: first query has no extension chain; physical belongs to instance.
            unsafe {
                (self.f.properties)(physical, &mut props);
            }
            if props.properties.api_version < API_1_2 {
                continue;
            }
            if node != 0 {
                if !supports(c"VK_EXT_physical_device_drm") {
                    continue;
                }
                driver.p_next = from_mut(&mut drm).cast();
            }
            props.p_next = from_mut(&mut driver).cast();
            // SAFETY: Vulkan 1.2 driver properties and supported DRM query have live writable storage.
            unsafe {
                (self.f.properties)(physical, &mut props);
            }
            if node == 0 {
                if driver.driver_id != 13 {
                    continue;
                } // VK_DRIVER_ID_MESA_LLVMPIPE
            } else {
                let major = ((node >> 8) & 0xfff) | ((node >> 32) & 0xfffff000);
                let minor = (node & 255) | ((node >> 12) & 0xffffff00);
                if drm.has_render == 0
                    || drm.render_major != major as i64
                    || drm.render_minor != minor as i64
                {
                    continue;
                }
            }
            let sem = PhysicalDeviceExternalSemaphoreInfo {
                handle_type: 16,
                ..Default::default()
            };
            let mut caps = ExternalSemaphoreProperties::default();
            // SAFETY: initialized input/output for core 1.1 external semaphore query.
            unsafe {
                (self.f.external_sem)(physical, &sem, &mut caps);
            }
            if caps.external_semaphore_features & 1 == 0 {
                return Err(Error::other("SYNC_FD semaphore export unsupported"));
            }
            let mut count = 0;
            // SAFETY: count-only query followed by correctly sized queue family array.
            let families = unsafe {
                (self.f.families)(physical, &mut count, null_mut());
                let mut families = vec![QueueFamilyProperties::default(); count as usize];
                (self.f.families)(physical, &mut count, families.as_mut_ptr());
                families.truncate(count as usize);
                families
            };
            let family = families
                .iter()
                .position(|f| f.queue_count != 0 && f.queue_flags & 3 == 3)
                .ok_or_else(|| Error::other("no graphics + compute queue"))?
                as u32;
            return Ok(Pick {
                copy_supported: caps.external_semaphore_features & 2 != 0
                    && COPY_EXTENSIONS.iter().all(|e| supports(e)),
                physical,
                family,
                name: string(&props.properties.device_name),
                driver: string(&driver.driver_name),
            });
        }
        Err(Error::other(format!(
            "no matching Vulkan 1.2 device with dma-buf and external semaphore fd support for dev_t {node}"
        )))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: all logical devices are destroyed before Instance drops.
        unsafe { (self.f.destroy)(self.handle, null()) }
    }
}
