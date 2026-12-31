use super::ffi::*;
use super::loader::Library;
use super::result::check;
use std::io::Result;
use std::ptr::{from_ref, null, null_mut};

/// `VK_API_VERSION_1_2`: variant 0, major 1, minor 2, patch 0.
pub const VK_API_VERSION_1_2: u32 = (1 << 22) | (2 << 12);

/// Loaded Vulkan library and instance. Owns the loader until the instance is destroyed.
pub struct Instance {
    _lib: Library,
    _driver: Option<Library>,
    handle: Handle,
    get: GetProc,
    functions: InstanceFns,
}

impl Instance {
    /// The instance. Owned by `self`: do not destroy it.
    #[inline]
    pub fn handle(&self) -> Handle {
        self.handle
    }

    /// The `vkGetInstanceProcAddr` that created the instance.
    #[inline]
    pub fn get(&self) -> GetProc {
        self.get
    }

    /// Instance-level function table, also used by other `vk` modules.
    #[inline]
    pub fn functions(&self) -> &InstanceFns {
        &self.functions
    }

    /// Opens the system loader, on `driver` alone when given.
    ///
    /// # Safety
    ///
    /// `driver`'s function must be a `vkGetInstanceProcAddr` of that library.
    pub unsafe fn open(driver: Option<(Library, GetProc)>) -> Result<Self> {
        let (lib, get) = Library::open()?;
        // SAFETY: the loader's own lookup, for global commands.
        let global = unsafe { Global::load(get, null_mut()) }?;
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

        // SAFETY: `handle` was just created and has no other owner.
        unsafe { Self::adopt(lib, driver.map(|(library, _)| library), get, handle) }
    }

    /// Takes over the new instance `handle`; destroys it if its functions do not load.
    ///
    /// # Safety
    ///
    /// `handle` must be a live instance that `get`, a function of `lib` or `driver`, created.
    /// Nothing else may own it.
    pub unsafe fn adopt(
        lib: Library,
        driver: Option<Library>,
        get: GetProc,
        handle: Handle,
    ) -> Result<Self> {
        // SAFETY: upheld by the caller.
        let destructor = unsafe { InstanceDestroy::load(get, handle) }?;
        // SAFETY: upheld by the caller.
        let functions = unsafe { InstanceFns::load(get, handle) }.inspect_err(|_| {
            // SAFETY: live instance with no logical devices.
            unsafe { (destructor.destroy)(handle, null()) }
        })?;

        Ok(Self {
            _lib: lib,
            _driver: driver,
            handle,
            get,
            functions,
        })
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: all logical devices are destroyed before Instance drops.
        unsafe { (self.functions.destroy)(self.handle, null()) }
    }
}
