//! An instance created on a driver itself, without the Vulkan loader. While the
//! compositor holds `CAP_SYS_NICE`, the loader must not run: it reads layer, driver and
//! settings files from user-writable places (`$XDG_CONFIG_HOME/vulkan/loader_settings.d`,
//! `$XDG_DATA_HOME/vulkan/icd.d`, `~/.nix-profile/share`, ...). The driver comes from a
//! system ICD manifest directory (`loader::Library::driver`) and is called through its
//! `vk_icdGetInstanceProcAddr`, as the loader would, so no other library is consulted.

use super::ffi::*;
use super::instance::{Instance, VK_API_VERSION_1_2};
use super::loader::Library;
use super::result::check;
use std::io::Result;
use std::ptr::{null, null_mut};

impl Instance {
    /// Creates the instance on `driver` alone: no loader, no layers, no other ICD.
    ///
    /// # Safety
    ///
    /// `driver`'s function must be the `vk_icdGetInstanceProcAddr` of that library.
    pub unsafe fn open_icd(driver: (Library, GetProc)) -> Result<Self> {
        let (lib, get) = driver;
        lib.negotiate()?;
        // SAFETY: upheld by the caller.
        let global = unsafe { Global::load(get, null_mut()) }?;
        let app = ApplicationInfo {
            api_version: VK_API_VERSION_1_2,
            ..Default::default()
        };
        let info = InstanceCreateInfo {
            p_application_info: &app,
            ..Default::default()
        };
        let mut handle = null_mut();

        // SAFETY: Vulkan 1.2, valid creation info, no extensions or layers, default allocator.
        unsafe {
            check(
                (global.create)(&info, null(), &mut handle),
                "vkCreateInstance",
            )?;
        }

        // SAFETY: `handle` was just created and has no other owner.
        unsafe { Self::adopt(lib, None, get, handle) }
    }
}
