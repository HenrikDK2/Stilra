use super::ffi::*;
use super::loader::Library;
use super::{DevT, SEMAPHORE_HANDLE_SYNC_FD, check};
use std::ffi::CStr;
use std::io::{Error, Result};
use std::ptr::{from_mut, from_ref, null, null_mut};

/// Required for DRM scanout, optional for headless scene attachments.
pub(super) const MODIFIERS: &CStr = c"VK_EXT_image_drm_format_modifier";
/// Device extensions every selected device must expose and `Device::open` enables.
pub(super) const REQUIRED: [&CStr; 3] = [
    c"VK_KHR_external_memory_fd",
    c"VK_EXT_external_memory_dma_buf",
    c"VK_KHR_external_semaphore_fd",
];

/// Extra device extensions needed by the external host copier, enabled when all exist.
pub(super) const COPY_EXTENSIONS: [&CStr; 2] = [
    c"VK_EXT_queue_family_foreign",
    c"VK_EXT_external_memory_host",
];

/// Imports client-independent pixel pages as transfer sources.
pub(super) const HOST_IMPORT: &CStr = c"VK_EXT_external_memory_host";

/// Queue global priority, promoted from the EXT variant; both share struct layout and values.
const GLOBAL_PRIORITY: [&CStr; 2] = [c"VK_KHR_global_priority", c"VK_EXT_global_priority"];

/// Extension needed to match a device against a render node `dev_t`.
const DRM_PROPERTIES_EXTENSION: &CStr = c"VK_EXT_physical_device_drm";

/// `VK_API_VERSION_1_2`: variant 0, major 1, minor 2, patch 0.
const VK_API_VERSION_1_2: u32 = (1 << 22) | (2 << 12);

/// `VK_INCOMPLETE`: the output array was too small for all items.
const VK_INCOMPLETE: i32 = 5;

/// `VK_DRIVER_ID_MESA_LLVMPIPE`: the lavapipe CPU driver.
const VK_DRIVER_ID_MESA_LLVMPIPE: u32 = 13;

/// `VK_EXTERNAL_SEMAPHORE_FEATURE_EXPORTABLE_BIT`.
const SEMAPHORE_FEATURE_EXPORTABLE: u32 = 0x1;

/// `VK_EXTERNAL_SEMAPHORE_FEATURE_IMPORTABLE_BIT`.
const SEMAPHORE_FEATURE_IMPORTABLE: u32 = 0x2;

/// `VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT`.
const QUEUE_GRAPHICS_AND_COMPUTE: u32 = 0x1 | 0x2;

/// Loaded Vulkan library and instance. Owns the loader until the instance is destroyed.
pub(super) struct Instance {
    pub(super) _lib: Library,
    pub(super) _driver: Option<Library>,
    pub(super) handle: Handle,
    pub(super) get: GetProc,
    /// Instance-level function table, also used by other `vk` modules.
    pub functions: InstanceFns,
}

/// Physical device and queue family chosen by `Instance::select_device`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent device capability flags"
)]
pub(super) struct SelectedDevice {
    pub modifiers: bool,
    /// Device semaphores can be imported again and all `COPY_EXTENSIONS` exist.
    pub copy_supported: bool,
    /// `HOST_IMPORT` exists, so surface pixel pages can back transfer buffers.
    pub host_import: bool,
    /// The global-priority extension this device exposes, if any.
    pub global_priority: Option<&'static CStr>,
    pub physical: Handle,
    pub memory_budget: Option<super::memory::BudgetQuery>,
    /// First queue family with both graphics and compute support.
    pub family: u32,
    pub timestamp_bits: u32,
    pub timestamp_period: f32,
    pub calibrated_timestamps: bool,
    pub name: String,
    pub driver: String,
}

/// Properties read while matching a candidate device.
struct CandidateProperties {
    driver_id: u32,
    /// Filled only when a nonzero render node was requested.
    drm: PhysicalDeviceDrmPropertiesEXT,
    name: String,
    driver: String,
    timestamp_period: f32,
}

/// Device extension list returned by `vkEnumerateDeviceExtensionProperties`.
struct DeviceExtensions(Vec<ExtensionProperties>);

impl DeviceExtensions {
    fn supports(&self, name: &CStr) -> bool {
        self.0
            .iter()
            .any(|extension| CStr::from_bytes_until_nul(&extension.extension_name) == Ok(name))
    }

    fn supports_all(&self, names: &[&CStr]) -> bool {
        names.iter().all(|name| self.supports(name))
    }

    /// The names in `names` this device lacks, for diagnostics.
    fn missing(&self, names: &[&CStr]) -> Vec<String> {
        names
            .iter()
            .filter(|name| !self.supports(name))
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }
}

/// Runs a Vulkan two-call enumeration: count query, then fill, retrying on `VK_INCOMPLETE`.
fn list<T: Default + Clone>(mut get: impl FnMut(*mut u32, *mut T) -> i32) -> Result<Vec<T>> {
    loop {
        let mut count = 0;
        check(get(&mut count, null_mut()), "Vulkan enumeration count")?;
        let mut items = vec![T::default(); count as usize];

        if count == 0 {
            return Ok(items);
        }

        let result = get(&mut count, items.as_mut_ptr());

        if result == VK_INCOMPLETE {
            continue;
        }

        check(result, "Vulkan enumeration")?;
        items.truncate(count as usize);
        return Ok(items);
    }
}

/// Converts a nul-padded fixed-size C string field to an owned string.
fn string(bytes: &[u8]) -> String {
    let until_nul = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(until_nul).into_owned()
}

/// Major and minor numbers of a Linux `dev_t`, as in glibc `sysmacros.h`.
pub(super) fn device_numbers(device: DevT) -> (u64, u64) {
    let major = ((device >> 8) & 0xfff) | ((device >> 32) & 0xfffff000);
    let minor = (device & 255) | ((device >> 12) & 0xffffff00);

    (major, minor)
}

/// Checks the identity requested by `render_node`: lavapipe for zero, else that render node.
fn matches_render_node(properties: &CandidateProperties, render_node: DevT) -> bool {
    if render_node == 0 {
        return properties.driver_id == VK_DRIVER_ID_MESA_LLVMPIPE;
    }

    let drm = &properties.drm;
    let (major, minor) = device_numbers(render_node);

    drm.has_render != 0 && drm.render_major == major as i64 && drm.render_minor == minor as i64
}

impl Instance {
    pub fn open(driver: Option<(Library, GetProc)>) -> Result<Self> {
        let (lib, get) = Library::open()?;
        let global = Global::load(get, null_mut())?;
        let app = ApplicationInfo {
            api_version: VK_API_VERSION_1_2,
            ..Default::default()
        };

        let extensions = [c"VK_LUNARG_direct_driver_loading".as_ptr()];
        let direct = driver
            .as_ref()
            .map(|(_, get_proc)| DirectDriverLoadingInfo {
                get_proc: Some(*get_proc),
                ..Default::default()
            });
        let list = direct.as_ref().map(|info| DirectDriverLoadingList {
            // VK_DIRECT_DRIVER_LOADING_MODE_EXCLUSIVE_LUNARG skips discovery.
            mode: 0,
            driver_count: 1,
            p_drivers: from_ref(info),
            ..Default::default()
        });
        let info = InstanceCreateInfo {
            p_application_info: &app,
            p_next: list.as_ref().map_or(null(), |list| from_ref(list).cast()),
            enabled_extension_count: u32::from(list.is_some()),
            pp_enabled_extension_names: extensions.as_ptr(),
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
        let functions = InstanceFns::load(get, handle).inspect_err(|_| {
            // SAFETY: live instance with no logical devices.
            unsafe { (destructor.destroy)(handle, null()) }
        })?;

        Ok(Self {
            _lib: lib,
            _driver: driver.map(|(library, _)| library),
            handle,
            get,
            functions,
        })
    }

    /// Picks the first physical device, in enumeration order, that:
    /// - exposes all `REQUIRED` extensions and Vulkan 1.2;
    /// - is lavapipe when `render_node` is zero, else reports that DRM render node.
    ///
    /// The matching device must then export SYNC_FD semaphores and have a graphics and
    /// compute queue family; otherwise selection fails instead of trying later devices.
    pub fn select_device(&self, render_node: DevT) -> Result<SelectedDevice> {
        // SAFETY: list supplies either null or space for count handles.
        let devices = list(|count, handles| unsafe {
            (self.functions.enumerate)(self.handle, count, handles)
        })?;

        let mut skipped = Vec::new();

        for physical in devices {
            let extensions = self.device_extensions(physical)?;
            let modifiers = extensions.supports(MODIFIERS);

            if !extensions.supports_all(&REQUIRED) || (render_node != 0 && !modifiers) {
                let mut missing = extensions.missing(&REQUIRED);

                if render_node != 0 && !modifiers {
                    missing.push(MODIFIERS.to_string_lossy().into_owned());
                }

                skipped.push(missing.join(", "));
                continue;
            }

            let Some(properties) = self.candidate_properties(physical, &extensions, render_node)
            else {
                continue;
            };

            if !matches_render_node(&properties, render_node) {
                continue;
            }

            let semaphore_features = self.sync_fd_semaphore_features(physical);

            if semaphore_features & SEMAPHORE_FEATURE_EXPORTABLE == 0 {
                return Err(Error::other("SYNC_FD semaphore export unsupported"));
            }

            let (family, timestamp_bits) = self.graphics_compute_family(physical)?;
            return Ok(SelectedDevice {
                modifiers,
                copy_supported: modifiers
                    && semaphore_features & SEMAPHORE_FEATURE_IMPORTABLE != 0
                    && extensions.supports_all(&COPY_EXTENSIONS),
                host_import: extensions.supports(HOST_IMPORT),
                global_priority: GLOBAL_PRIORITY
                    .into_iter()
                    .find(|name| extensions.supports(name)),
                physical,
                memory_budget: extensions
                    .supports(super::memory::BUDGET_EXTENSION)
                    .then_some(self.functions.memory2),
                family,
                timestamp_bits,
                timestamp_period: properties.timestamp_period,
                calibrated_timestamps: extensions.supports(super::timestamps::CALIBRATED),
                name: properties.name,
                driver: properties.driver,
            });
        }

        let hint = if skipped.is_empty() {
            String::new()
        } else {
            format!(
                "; devices lacked: [{}]. A Mesa without these (e.g. apt lavapipe) cannot run \
                 the compositor: run through the Nix dev shell (tools/scripts/dev/dev <cmd>)",
                skipped.join("] ["),
            )
        };

        Err(Error::other(format!(
            "no matching Vulkan 1.2 device with dma-buf and external semaphore fd support \
             for dev_t {render_node}{hint}"
        )))
    }

    fn device_extensions(&self, physical: Handle) -> Result<DeviceExtensions> {
        // SAFETY: physical belongs to instance; list sizes both calls; null layer
        // selects the driver's own extensions.
        let extensions = list(|count, properties| unsafe {
            (self.functions.extensions)(physical, null(), count, properties)
        })?;
        Ok(DeviceExtensions(extensions))
    }

    /// Reads core, driver and, for a nonzero `render_node`, DRM properties.
    /// Returns `None` for devices older than Vulkan 1.2 or without the DRM query.
    fn candidate_properties(
        &self,
        physical: Handle,
        extensions: &DeviceExtensions,
        render_node: DevT,
    ) -> Option<CandidateProperties> {
        let mut drm = PhysicalDeviceDrmPropertiesEXT::default();
        let mut driver = PhysicalDeviceDriverProperties::default();
        let mut props = PhysicalDeviceProperties2::default();

        // SAFETY: first query has no extension chain; physical belongs to instance.
        unsafe {
            (self.functions.properties)(physical, &mut props);
        }

        if props.properties.api_version < VK_API_VERSION_1_2 {
            return None;
        }

        if render_node != 0 {
            if !extensions.supports(DRM_PROPERTIES_EXTENSION) {
                return None;
            }

            driver.p_next = from_mut(&mut drm).cast();
        }

        props.p_next = from_mut(&mut driver).cast();

        // SAFETY: Vulkan 1.2 guarantees driver properties; the DRM struct is chained only
        // when its extension exists. Every chained struct lives on this stack frame.
        unsafe {
            (self.functions.properties)(physical, &mut props);
        }

        Some(CandidateProperties {
            driver_id: driver.driver_id,
            drm,
            name: string(&props.properties.device_name),
            driver: string(&driver.driver_name),
            timestamp_period: props.properties.timestamp_period,
        })
    }

    /// `VkExternalSemaphoreFeatureFlags` for SYNC_FD semaphore handles.
    fn sync_fd_semaphore_features(&self, physical: Handle) -> u32 {
        let info = PhysicalDeviceExternalSemaphoreInfo {
            handle_type: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };

        let mut capabilities = ExternalSemaphoreProperties::default();

        // SAFETY: initialized input/output for core 1.1 external semaphore query.
        unsafe {
            (self.functions.external_sem)(physical, &info, &mut capabilities);
        }

        capabilities.external_semaphore_features
    }

    /// Index of the first queue family with queues and both graphics and compute.
    fn graphics_compute_family(&self, physical: Handle) -> Result<(u32, u32)> {
        let mut count = 0;
        // SAFETY: count-only query followed by correctly sized queue family array.
        let families = unsafe {
            (self.functions.families)(physical, &mut count, null_mut());
            let mut families = vec![QueueFamilyProperties::default(); count as usize];
            (self.functions.families)(physical, &mut count, families.as_mut_ptr());
            families.truncate(count as usize);
            families
        };

        let index = families
            .iter()
            .position(|family| {
                family.queue_count != 0
                    && family.queue_flags & QUEUE_GRAPHICS_AND_COMPUTE == QUEUE_GRAPHICS_AND_COMPUTE
            })
            .ok_or_else(|| Error::other("no graphics + compute queue"))?;

        Ok((index as u32, families[index].timestamp_valid_bits))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: all logical devices are destroyed before Instance drops.
        unsafe { (self.functions.destroy)(self.handle, null()) }
    }
}
