//! Which physical device the renderer runs on.
use super::ffi::*;
use super::instance::{Instance, VK_API_VERSION_1_2};
use super::{DevT, SEMAPHORE_HANDLE_SYNC_FD, check};
use std::ffi::CStr;
use std::io::{Error, Result};
use std::ptr::{from_mut, null, null_mut};

/// Required for DRM scanout, optional for headless scene attachments.
pub(super) const MODIFIERS: &CStr = c"VK_EXT_image_drm_format_modifier";
/// Device extensions every selected device must expose and `Device::open` enables.
pub(super) const REQUIRED: [&CStr; 3] = [
    c"VK_KHR_external_memory_fd",
    c"VK_EXT_external_memory_dma_buf",
    c"VK_KHR_external_semaphore_fd",
];

/// Scanout and sampled images both transfer ownership to FOREIGN.
pub(super) const SCANOUT_EXTENSIONS: [&CStr; 2] = [MODIFIERS, c"VK_EXT_queue_family_foreign"];

/// Imports client-independent pixel pages as transfer sources.
pub(super) const HOST_IMPORT: &CStr = c"VK_EXT_external_memory_host";

/// Queue global priority, promoted from the EXT variant; both share struct layout and values.
const GLOBAL_PRIORITY: [&CStr; 2] = [c"VK_KHR_global_priority", c"VK_EXT_global_priority"];

/// Extension needed to match a device against a render node `dev_t`.
const DRM_PROPERTIES_EXTENSION: &CStr = c"VK_EXT_physical_device_drm";

/// `VK_INCOMPLETE`: the output array was too small for all items.
const VK_INCOMPLETE: i32 = 5;

/// `VK_DRIVER_ID_MESA_LLVMPIPE`: the lavapipe CPU driver.
pub(super) const VK_DRIVER_ID_MESA_LLVMPIPE: u32 = 13;

/// Whether a Vulkan 1.2 `driverID` identifies Mesa lavapipe (CPU Vulkan).
pub(super) fn is_lavapipe_driver(driver_id: u32) -> bool {
    driver_id == VK_DRIVER_ID_MESA_LLVMPIPE
}

/// `VK_EXTERNAL_SEMAPHORE_FEATURE_EXPORTABLE_BIT`.
const SEMAPHORE_FEATURE_EXPORTABLE: u32 = 0x1;

/// `VK_EXTERNAL_SEMAPHORE_FEATURE_IMPORTABLE_BIT`.
const SEMAPHORE_FEATURE_IMPORTABLE: u32 = 0x2;

/// `VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT`.
const QUEUE_GRAPHICS_AND_COMPUTE: u32 = 0x1 | 0x2;

/// Physical device and queue family chosen by `Instance::select_device`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent device capability flags"
)]
pub(super) struct SelectedDevice {
    pub modifiers: bool,
    /// Device semaphores can be imported again and host import is available.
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
    /// Whether the physical device is Mesa lavapipe (CPU Vulkan).
    pub is_lavapipe: bool,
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

    fn copy_supported(&self, features: u32) -> bool {
        self.supports_all(&SCANOUT_EXTENSIONS)
            && features & SEMAPHORE_FEATURE_IMPORTABLE != 0
            && self.supports(HOST_IMPORT)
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

/// Checks the identity requested by `render_node`: lavapipe for zero, else that render node.
fn matches_render_node(properties: &CandidateProperties, render_node: DevT) -> bool {
    if render_node == 0 {
        return is_lavapipe_driver(properties.driver_id);
    }

    let drm = &properties.drm;
    let [major, minor] = stilra_sys::device_number(render_node);

    drm.has_render != 0
        && drm.render_major == i64::from(major)
        && drm.render_minor == i64::from(minor)
}

impl Instance {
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
            let modifiers = extensions.supports_all(&SCANOUT_EXTENSIONS);

            if !extensions.supports_all(&REQUIRED) || (render_node != 0 && !modifiers) {
                let mut missing = extensions.missing(&REQUIRED);

                if render_node != 0 && !modifiers {
                    missing.extend(extensions.missing(&SCANOUT_EXTENSIONS));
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
                copy_supported: extensions.copy_supported(semaphore_features),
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
                is_lavapipe: is_lavapipe_driver(properties.driver_id),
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

#[cfg(test)]
mod tests;
