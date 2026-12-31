//! The logical device: opening it on the right driver, and its capabilities.
use super::ffi::*;
use super::instance::Instance;
use super::*;
use std::ptr::{from_mut, from_ref, null, null_mut};

/// Logical Vulkan device with one queue, plus a prerecorded empty command buffer
/// whose submissions report completion through `Device::submit`.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent device capability flags"
)]
pub struct Device {
    pub(crate) instance: Instance,
    pub(crate) physical: Handle,
    pub(crate) memory_budget: Option<memory::BudgetQuery>,
    pub(crate) device: Handle,
    /// Device-level function table, also used by other `vk` modules.
    pub(crate) functions: DeviceFns,
    pub(crate) modifier_fns: Option<ModifierFns>,
    /// Cached dma-buf transfer-source import capability and `vkGetMemoryFdPropertiesKHR`.
    pub(crate) shm_import: memory::ShmImportCache,
    pub(crate) queue: Handle,
    /// Queue family of `queue`, with graphics and compute support.
    pub(crate) family: u32,
    pub(crate) timestamps: Option<timestamps::Support>,
    pub(crate) profile_timeline: Option<TimelineFns>,
    /// External host copies are available (see `SelectedDevice::copy_supported`).
    pub(crate) copy_supported: bool,
    /// Pixel pages can be imported as transfer-source buffers (see `host_pixels`).
    pub(crate) host_import: bool,
    /// `samplerYcbcrConversion` is enabled: the renderer samples Y'CbCr images.
    pub(crate) ycbcr_supported: bool,
    /// Whether this device runs on lavapipe (CPU Vulkan).
    pub(crate) is_lavapipe: bool,
    pub(crate) pool: Handle,
    /// Empty simultaneous-use command buffer submitted by `Device::submit`.
    pub(crate) buffer: Handle,
    /// Semaphore and fence pairs, reused once their fence signals.
    pub(crate) slots: Vec<command::Slot>,
    /// A submission failed after taking a slot; the device must be reopened.
    pub(crate) submission_failed: bool,
    /// A fence wait timed out: later waits are short until one signals, so a stuck client fence
    /// stalls the thread once, and the device is never torn down (see `leak`).
    pub(crate) wedged: FenceBudget,
    pub(crate) name: String,
    pub(crate) driver: String,
    pub(crate) loader: String,
    pub(crate) global_priority: GlobalPriority,
}

impl Device {
    /// The physical device. Owned by `self`: do not destroy it.
    #[inline]
    pub fn physical(&self) -> Handle {
        self.physical
    }

    /// The logical device. Owned by `self`: do not destroy it.
    #[inline]
    pub fn device(&self) -> Handle {
        self.device
    }

    /// The graphics queue. Owned by `self`: do not destroy it.
    #[inline]
    pub fn queue(&self) -> Handle {
        self.queue
    }

    /// The command pool. Owned by `self`: do not destroy it.
    #[inline]
    pub fn pool(&self) -> Handle {
        self.pool
    }

    #[inline]
    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    #[inline]
    pub fn functions(&self) -> &DeviceFns {
        &self.functions
    }

    /// The table every submission of this device calls through.
    ///
    /// # Safety
    ///
    /// Each replaced entry must behave as the Vulkan command it stands for.
    #[inline]
    pub unsafe fn functions_mut(&mut self) -> &mut DeviceFns {
        &mut self.functions
    }

    #[inline]
    pub fn modifier_fns(&self) -> Option<&ModifierFns> {
        self.modifier_fns.as_ref()
    }

    #[inline]
    pub fn shm_import(&self) -> &memory::ShmImportCache {
        &self.shm_import
    }

    #[inline]
    pub fn memory_budget(&self) -> Option<memory::BudgetQuery> {
        self.memory_budget
    }

    /// Queue family of the queue, with graphics and compute support.
    #[inline]
    pub fn family(&self) -> u32 {
        self.family
    }

    #[inline]
    pub fn timestamps(&self) -> Option<&timestamps::Support> {
        self.timestamps.as_ref()
    }

    #[inline]
    pub fn profile_timeline(&self) -> Option<&TimelineFns> {
        self.profile_timeline.as_ref()
    }

    /// External host copies are available (see `SelectedDevice::copy_supported`).
    #[inline]
    pub fn copy_supported(&self) -> bool {
        self.copy_supported
    }

    /// Pixel pages can be imported as transfer-source buffers (see `host_pixels`).
    #[inline]
    pub fn host_import(&self) -> bool {
        self.host_import
    }

    /// A submission failed after taking a slot; the device must be reopened.
    #[inline]
    pub fn submission_failed(&self) -> bool {
        self.submission_failed
    }

    #[inline]
    pub fn wedged(&self) -> &FenceBudget {
        &self.wedged
    }
}

impl Device {
    /// The renderer can sample Y'CbCr images through a sampler conversion.
    pub fn samples_ycbcr(&self) -> bool {
        self.ycbcr_supported
    }

    /// Opens the device for `render_node`; zero selects lavapipe.
    /// See `device_selection::select_device` for the selection criteria.
    pub fn open(render_node: DevT) -> Result<Self> {
        Self::open_with_profile_wait(render_node, false)
    }

    /// Also enable the optional timeline for private profiler dependency probes.
    /// ```
    /// # fn open(node: u64) -> std::io::Result<()> {
    /// let _device = stilra_sys_vulkan_device::Device::open_with_profile_wait(node, true)?;
    /// # Ok(()) }
    /// ```
    pub fn open_with_profile_wait(render_node: DevT, profile_wait: bool) -> Result<Self> {
        // While CAP_SYS_NICE is held, never the loader and never its enumeration: both read
        // user-writable files. The renderer opens normally after the drop.
        if stilra_sys::privilege::nice() == stilra_sys::privilege::Nice::Held {
            return Self::open_without_loader(render_node, profile_wait);
        }

        let reason = match loader::Library::driver(render_node) {
            // SAFETY: `Library::driver` paired the library with its own lookup.
            Ok(driver) => match unsafe { Instance::open(Some(driver)) }
                .and_then(|instance| Self::open_on(instance, render_node, profile_wait))
            {
                Ok(device) => {
                    device.release_llvm();
                    return Ok(device);
                }
                Err(error) => error.to_string(),
            },
            Err(reason) => reason.to_string(),
        };

        // Enumeration maps every installed ICD (lavapipe pulls in LLVM, ~80 MiB resident).
        // SAFETY: no driver function is passed.
        let instance = unsafe { Instance::open(None) }?;
        let mut device = Self::open_on(instance, render_node, profile_wait)?;
        device.loader = format!("enumerated: {reason}");
        device.release_llvm();

        Ok(device)
    }

    /// Opens the device on its system ICD alone (`Instance::open_icd`); fails rather than
    /// enumerate when no system manifest maps to it.
    pub fn open_without_loader(render_node: DevT, profile_wait: bool) -> Result<Self> {
        let driver = loader::Library::driver(render_node).map_err(std::io::Error::other)?;
        // SAFETY: `Library::driver` paired the library with its own lookup.
        let instance = unsafe { Instance::open_icd(driver) }?;
        let mut device = Self::open_on(instance, render_node, profile_wait)?;
        device.loader = "icd".into();
        device.release_llvm();

        Ok(device)
    }

    /// Drops resident `libLLVM` pages that a non-lavapipe driver keeps mapped but never runs.
    fn release_llvm(&self) {
        llvm_trim::release(&self.driver);
    }

    /// `direct` when only the matching driver was loaded, `icd` when it was used without the
    /// loader (`CAP_SYS_NICE` held), else `enumerated: <reason>`.
    pub fn loader(&self) -> &str {
        &self.loader
    }

    fn open_on(instance: Instance, render_node: DevT, profile_wait: bool) -> Result<Self> {
        let selected = device_selection::select_device(&instance, render_node)?;

        let priority = 1.0;
        // SAFETY: the physical device was just selected from this instance.
        let calibrated = selected.calibrated_timestamps
            && unsafe { timestamps::supports_calibration(&instance, selected.physical) };
        let extensions = device_extensions::enabled(&selected, calibrated);

        // Y'CbCr sampling is optional: without it those buffers take the host copy.
        let mut timeline = TimelineFeatures::default();
        let mut ycbcr = PhysicalDeviceSamplerYcbcrConversionFeatures {
            p_next: if profile_wait {
                from_mut(&mut timeline).cast()
            } else {
                null_mut()
            },
            ..Default::default()
        };

        let mut features = PhysicalDeviceFeatures2 {
            p_next: from_mut(&mut ycbcr).cast(),
            ..Default::default()
        };

        // SAFETY: the physical device belongs to the instance; the output chain
        // lives on this stack frame.
        unsafe { (instance.functions().features)(selected.physical, &mut features) };

        let ycbcr_supported = ycbcr.sampler_ycbcr_conversion != 0;
        let enable = PhysicalDeviceSamplerYcbcrConversionFeatures {
            sampler_ycbcr_conversion: ycbcr.sampler_ycbcr_conversion,
            p_next: ycbcr.p_next,
            ..Default::default()
        };

        let mut device = null_mut();
        let skipped = global_priority::skipped(selected.global_priority);

        let (code, global_priority) = global_priority::create(skipped, |chain| {
            let queue = DeviceQueueCreateInfo {
                p_next: chain.map_or(null(), |chain| from_ref(chain).cast()),
                queue_family_index: selected.family,
                queue_count: 1,
                p_queue_priorities: &priority,
                ..Default::default()
            };
            let mut enabled = extensions.clone();

            if let (Some(name), Some(_)) = (selected.global_priority, chain) {
                enabled.push(name.as_ptr());
            }

            let info = DeviceCreateInfo {
                p_next: if ycbcr_supported || timeline.timeline_semaphore != 0 {
                    from_ref(&enable).cast()
                } else {
                    null()
                },
                queue_create_info_count: 1,
                p_queue_create_infos: &queue,
                enabled_extension_count: enabled.len() as u32,
                pp_enabled_extension_names: enabled.as_ptr(),
                ..Default::default()
            };

            // SAFETY: select_device verified family and extensions. All creation inputs
            // live through the call.
            unsafe { (instance.functions().create)(selected.physical, &info, null(), &mut device) }
        });
        check(code, "vkCreateDevice")?;

        // SAFETY: the instance's own lookup and the device it just created.
        let loaded = unsafe { DeviceFns::load(instance.functions().device_proc, device) };
        let functions = loaded.inspect_err(|_| {
            // SAFETY: device creation succeeded, no child objects exist.
            unsafe { (instance.functions().destroy_device)(device, null()) }
        })?;

        // SAFETY: `device` was just created from `instance`.
        let timestamps =
            unsafe { timestamps::Support::new(&instance, device, &selected, calibrated) };
        let profile_timeline = (timeline.timeline_semaphore != 0)
            .then(|| {
                // SAFETY: the live device of this instance.
                unsafe { TimelineFns::load(instance.functions().device_proc, device) }.ok()
            })
            .flatten();
        let mut result = Self {
            modifier_fns: None,
            shm_import: std::sync::OnceLock::new(),
            instance,
            physical: selected.physical,
            memory_budget: selected.memory_budget,
            device,
            functions,
            queue: null_mut(),
            family: selected.family,
            timestamps,
            profile_timeline,
            copy_supported: selected.copy_supported,
            host_import: selected.copy_supported || selected.host_import,
            ycbcr_supported,
            is_lavapipe: selected.is_lavapipe,
            pool: null_mut(),
            buffer: null_mut(),
            slots: Vec::new(),
            submission_failed: false,
            wedged: FenceBudget::default(),
            name: selected.name,
            driver: selected.driver,
            loader: "direct".into(),
            global_priority,
        };

        if selected.modifiers {
            // SAFETY: the live device of this instance.
            let modifier =
                unsafe { ModifierFns::load(result.instance.functions().device_proc, device) };
            result.modifier_fns = Some(modifier?);
        }

        result.init_commands(selected.family)?;

        Ok(result)
    }

    /// Physical device name reported by the driver.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Driver name reported by the driver.
    pub fn driver(&self) -> &str {
        &self.driver
    }

    /// Whether this device runs on lavapipe (CPU Vulkan).
    pub fn is_lavapipe(&self) -> bool {
        self.is_lavapipe
    }

    /// Whether the queue was created with a HIGH global priority.
    pub fn global_priority(&self) -> GlobalPriority {
        self.global_priority
    }
}

impl Device {
    /// Nanoseconds a fence wait may block; short once a wait timed out.
    #[inline]
    pub fn fence_timeout(&self) -> u64 {
        self.wedged.timeout()
    }

    /// [`check_wait`] that also feeds the result to [`Device::wedged`].
    #[inline]
    pub fn check_fence(&self, code: i32, call: &str) -> Result<()> {
        self.wedged.record(code);

        check_wait(code, call)
    }
}

/// Keep `owner` (and the device it holds) alive for the rest of the process.
/// Used after a fence timed out: `vkDeviceWaitIdle` in `Device::drop` has no
/// timeout and would block on the same stuck fence.
pub fn leak<T>(owner: &std::rc::Rc<T>) {
    std::mem::forget(std::rc::Rc::clone(owner));
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: sole owner; drain pending work before releasing children, then device.
        unsafe {
            (self.functions.idle)(self.device);

            for slot in &self.slots {
                (self.functions.drop_semaphore)(self.device, slot.semaphore, null());
                (self.functions.drop_fence)(self.device, slot.fence, null());
            }

            (self.functions.drop_pool)(self.device, self.pool, null());
            (self.instance.functions().destroy_device)(self.device, null());
        }
    }
}
