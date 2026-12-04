//! Launch the process with `VK_LOADER_LAYERS_DISABLE=*`. Setting it at exec
//! keeps implicit layers out before any threads start, without mutating the
//! process environment from safe, potentially multithreaded Rust callers.
//! No display, surface, or swapchain extensions are enabled.
mod canvas;
mod command;
mod staging;
mod texture;
mod upload;
pub use upload::Uploads;
mod submission;
pub use canvas::{Area, Canvas, Paint};
pub mod external;
mod ffi;
mod format;
mod instance;
mod loader;
mod pipelines;
mod quad;
mod target;
use ffi::*;
pub use format::{Format, Modifier};
use instance::Instance;
pub use pipelines::QuadPipelines;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
pub use target::OutputTarget;

/// Linux render-node st_rdev. Zero selects the CPU driver (lavapipe).
pub type DevT = u64;

fn check(code: i32, call: &str) -> Result<()> {
    if code == 0 {
        Ok(())
    } else if code == -4 {
        Err(Error::new(
            std::io::ErrorKind::BrokenPipe,
            format!("{call}: VK_ERROR_DEVICE_LOST"),
        ))
    } else {
        Err(Error::other(format!("{call}: VkResult {code}")))
    }
}

pub struct Device {
    instance: Instance,
    physical: Handle,
    device: Handle,
    f: DeviceFns,
    queue: Handle,
    family: u32,
    copy_supported: bool,
    pool: Handle,
    buffer: Handle,
    slots: Vec<command::Slot>,
    submission_failed: bool,
    name: String,
    driver: String,
}

impl Device {
    pub fn open(render_node: DevT) -> Result<Self> {
        let instance = Instance::open()?;
        let pick = instance.pick(render_node)?;
        let priority = 1.0;
        let queue = DeviceQueueCreateInfo {
            queue_family_index: pick.family,
            queue_count: 1,
            p_queue_priorities: &priority,
            ..Default::default()
        };
        let mut extensions = instance::REQUIRED.map(|s| s.as_ptr()).to_vec();
        if pick.copy_supported {
            extensions.extend(instance::COPY_EXTENSIONS.map(|s| s.as_ptr()));
        }
        let info = DeviceCreateInfo {
            queue_create_info_count: 1,
            p_queue_create_infos: &queue,
            enabled_extension_count: extensions.len() as u32,
            pp_enabled_extension_names: extensions.as_ptr(),
            ..Default::default()
        };
        let mut device = null_mut();
        // SAFETY: pick verified family and extensions; all creation inputs live through the call.
        unsafe {
            check(
                (instance.f.create)(pick.physical, &info, null(), &mut device),
                "vkCreateDevice",
            )?;
        }
        let f = DeviceFns::load(instance.f.device_proc, device).inspect_err(|_| {
            // SAFETY: device creation succeeded, no child objects exist.
            unsafe { (instance.f.destroy_device)(device, null()) }
        })?;
        let mut result = Self {
            instance,
            physical: pick.physical,
            device,
            f,
            queue: null_mut(),
            family: pick.family,
            copy_supported: pick.copy_supported,
            pool: null_mut(),
            buffer: null_mut(),
            slots: Vec::new(),
            submission_failed: false,
            name: pick.name,
            driver: pick.driver,
        };
        result.init_commands(pick.family)?;
        Ok(result)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn driver(&self) -> &str {
        &self.driver
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: sole owner; drain pending work before releasing children, then device.
        unsafe {
            (self.f.idle)(self.device);
            for slot in &self.slots {
                (self.f.drop_semaphore)(self.device, slot.semaphore, null());
                (self.f.drop_fence)(self.device, slot.fence, null());
            }
            (self.f.drop_pool)(self.device, self.pool, null());
            (self.instance.f.destroy_device)(self.device, null());
        }
    }
}
