//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec
//! keeps implicit layers out before any threads start, without mutating the
//! process environment from safe, potentially multithreaded Rust callers.
//! No display, surface, or swapchain extensions are enabled.
mod alloc_tag;
pub use alloc_tag::{
    Category, SIMULATED as MEMORY_SIMULATED, Tally, memory_peak_growth, memory_tallies,
    register_bench_probe, reset_memory_peak, tagged_memory, write_sim_json as write_memory_gauges,
};
mod blur;
mod blur_kernel;
mod blur_passes;
mod canvas;
mod capture_patch;
mod command;
mod commit_copy;
mod constants;
pub use commit_copy::TextureReadTiming;
mod commit_detach;
mod commit_pool;
pub use commit_detach::{DetachedRows, RowsTarget};
mod commit_stats;
mod dmabuf_frame;
pub use dmabuf_frame::{DmabufDraw, WriteFence};
mod dmabuf_texture;
pub use dmabuf_texture::DmabufTexture;
mod effect_pool;
mod hdr_pipelines;
mod host_pixels;
mod layers;
mod shm_probe;
pub use shm_probe::ProbeFailure;
mod shm_source;
pub use shm_source::{ShmFailure, ShmSource};
mod display_codes;
mod shm_memory;
pub use display_codes::Shown;
mod output_encode;
mod output_stage;
pub use output_stage::Light;
mod staging;
mod texture;
pub use texture::MAX_TEXTURE_EDGE;
mod upload;
mod upload_region;
pub use upload::Uploads;
mod submission;
pub use blur::{BlurSpec, Blurred, FrostedClient, Layer, LayerImage};
pub use canvas::{Area, Canvas, Paint};
pub use commit_stats::CommitStats;
mod display_overlay;
pub mod external;
mod fence_budget;
mod ffi;
use fence_budget::FenceBudget;
mod device_extensions;
mod format;
mod global_priority;
pub use global_priority::Outcome as GlobalPriority;
mod instance;
mod instance_icd;
mod llvm_trim;
mod loader;
mod loader_env;
mod loader_select;
pub use loader_env::privileged_env_blocker;
mod memory;
pub use memory::{CanvasMemory, HeapMemory, TextureMemory};
mod mirror;
mod pipeline_build;
mod pipeline_cache;
mod pipelines;
mod pq_read;
mod quad;
mod result;
use result::{FENCE_TIMEOUT_NS, VK_SUCCESS, VK_TIMEOUT, check, check_wait};
mod readback;
pub use readback::CapturePlanes;
mod downscale;
mod scanout;
mod sdr;
mod shadow;
pub mod sim_counters;
pub use downscale::{Downscale, DownscaleSource, inner as downscale_inner};
pub use scanout::ScanoutImage;
mod target;
mod timestamps;
mod ycbcr;
use ffi::*;
pub use format::{Format, Modifier};
use instance::Instance;
pub use pipelines::QuadPipelines;
use std::io::Result;
use std::ptr::{from_mut, from_ref, null, null_mut};
pub use target::OutputTarget;
pub use timestamps::{GpuSubmitTiming, GpuTiming};
mod profile_fences;
pub use profile_fences::fence_signal_ns;
mod pipeline_timing;
mod profile_wait;
pub use pipeline_timing::{PipelineTiming, profile_pipelines};
pub use ycbcr::{ChromaSite, Ycbcr, YcbcrModel};

/// Linux render-node st_rdev. Zero selects the CPU driver (lavapipe).
pub type DevT = u64;

/// `VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT`.
const SEMAPHORE_HANDLE_SYNC_FD: u32 = 0x10;

/// Logical Vulkan device with one queue, plus a prerecorded empty command buffer
/// whose submissions export sync_files (see `Device::submit`).
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent device capability flags"
)]
pub struct Device {
    instance: Instance,
    physical: Handle,
    memory_budget: Option<memory::BudgetQuery>,
    device: Handle,
    /// Device-level function table, also used by other `vk` modules.
    functions: DeviceFns,
    modifier_fns: Option<ModifierFns>,
    /// Cached dma-buf transfer-source import capability and `vkGetMemoryFdPropertiesKHR`.
    shm_import: shm_source::ShmImportCache,
    queue: Handle,
    /// Queue family of `queue`, with graphics and compute support.
    family: u32,
    timestamps: Option<timestamps::Support>,
    profile_timeline: Option<TimelineFns>,
    /// External host copies are available (see `SelectedDevice::copy_supported`).
    copy_supported: bool,
    /// Pixel pages can be imported as transfer-source buffers (see `host_pixels`).
    host_import: bool,
    /// `samplerYcbcrConversion` is enabled: the renderer samples Y'CbCr images.
    ycbcr_supported: bool,
    pool: Handle,
    /// Empty simultaneous-use command buffer submitted by `Device::submit`.
    buffer: Handle,
    /// Semaphore and fence pairs, reused once their fence signals.
    slots: Vec<command::Slot>,
    /// A submission failed after taking a slot; the device must be reopened.
    submission_failed: bool,
    /// A fence wait timed out: later waits are short until one signals, so a stuck client fence
    /// stalls the thread once, and the device is never torn down (see `leak`).
    wedged: FenceBudget,
    name: String,
    driver: String,
    loader: String,
    global_priority: GlobalPriority,
}

impl Device {
    /// Opens the device for `render_node`; zero selects lavapipe.
    /// See `Instance::select_device` for the selection criteria.
    pub fn open(render_node: DevT) -> Result<Self> {
        Self::open_with_profile_wait(render_node, false)
    }

    /// Also enable the optional timeline for private profiler dependency probes.
    /// ```
    /// # fn open(node: u64) -> std::io::Result<()> {
    /// let _device = stilra_sys_vulkan::vk::Device::open_with_profile_wait(node, true)?;
    /// # Ok(()) }
    /// ```
    pub fn open_with_profile_wait(render_node: DevT, profile_wait: bool) -> Result<Self> {
        // While CAP_SYS_NICE is held, never the loader and never its enumeration: both read
        // user-writable files. The renderer opens normally after the drop.
        if stilra_sys::privilege::nice() == stilra_sys::privilege::Nice::Held {
            return Self::open_without_loader(render_node, profile_wait);
        }

        let reason = match loader::Library::driver(render_node) {
            Ok(driver) => match Instance::open(Some(driver))
                .and_then(|instance| Self::open_on(instance, render_node, profile_wait))
            {
                Ok(device) => {
                    device.release_llvm();
                    return Ok(device);
                }
                Err(error) => error.to_string(),
            },
            Err(reason) => reason,
        };

        // Enumeration maps every installed ICD (lavapipe pulls in LLVM, ~80 MiB resident).
        let mut device = Self::open_on(Instance::open(None)?, render_node, profile_wait)?;
        device.loader = format!("enumerated: {reason}");
        device.release_llvm();

        Ok(device)
    }

    /// Opens the device on its system ICD alone (`Instance::open_icd`); fails rather than
    /// enumerate when no system manifest maps to it.
    fn open_without_loader(render_node: DevT, profile_wait: bool) -> Result<Self> {
        let driver = loader::Library::driver(render_node).map_err(std::io::Error::other)?;
        let mut device = Self::open_on(Instance::open_icd(driver)?, render_node, profile_wait)?;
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
        let selected = instance.select_device(render_node)?;

        let priority = 1.0;
        let calibrated =
            selected.calibrated_timestamps && instance.supports_calibration(selected.physical);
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
        unsafe { (instance.functions.features)(selected.physical, &mut features) };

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
            unsafe { (instance.functions.create)(selected.physical, &info, null(), &mut device) }
        });
        check(code, "vkCreateDevice")?;

        let functions =
            DeviceFns::load(instance.functions.device_proc, device).inspect_err(|_| {
                // SAFETY: device creation succeeded, no child objects exist.
                unsafe { (instance.functions.destroy_device)(device, null()) }
            })?;

        let timestamps = timestamps::Support::new(&instance, device, &selected, calibrated);
        let profile_timeline = (timeline.timeline_semaphore != 0)
            .then(|| TimelineFns::load(instance.functions.device_proc, device).ok())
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
            result.modifier_fns = Some(ModifierFns::load(
                result.instance.functions.device_proc,
                device,
            )?);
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

    /// Whether the queue was created with a HIGH global priority.
    pub fn global_priority(&self) -> GlobalPriority {
        self.global_priority
    }
}

impl Device {
    /// Nanoseconds a fence wait may block; short once a wait timed out.
    fn fence_timeout(&self) -> u64 {
        self.wedged.timeout()
    }

    /// [`check_wait`] that also feeds the result to [`Device::wedged`].
    fn check_fence(&self, code: i32, call: &str) -> Result<()> {
        self.wedged.record(code);

        check_wait(code, call)
    }
}

/// Keep `owner` (and the device it holds) alive for the rest of the process.
/// Used after a fence timed out: `vkDeviceWaitIdle` in `Device::drop` has no
/// timeout and would block on the same stuck fence.
fn leak<T>(owner: &std::rc::Rc<T>) {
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
            (self.instance.functions.destroy_device)(self.device, null());
        }
    }
}
