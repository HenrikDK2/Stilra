use super::ffi::*;
use std::ffi::{c_char, c_void};
use std::io::{Error, Result};

type Ptr = *mut c_void;

/// `RTLD_NOW` from `<dlfcn.h>`: resolve all symbols at load time.
const RTLD_NOW: i32 = 2;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> Ptr;
    fn dlsym(lib: Ptr, name: *const c_char) -> Ptr;
    fn dlclose(lib: Ptr) -> i32;
}

/// `dlopen` handle of the Vulkan loader, closed on drop.
pub(super) struct Library(Ptr);

impl Library {
    /// Loads `libvulkan.so.1` and returns it with `vkGetInstanceProcAddr`.
    /// Fails unless implicit layers were disabled at process start.
    pub fn open() -> Result<(Self, GetProc)> {
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            return Err(Error::other(
                "set VK_LOADER_LAYERS_DISABLE=* before process startup",
            ));
        }

        // SAFETY: static nul-terminated soname, RTLD_NOW, handle retained through all calls.
        let lib = Self(unsafe { dlopen(c"libvulkan.so.1".as_ptr(), RTLD_NOW) });

        if lib.0.is_null() {
            return Err(Error::other("dlopen libvulkan.so.1 failed"));
        }

        // SAFETY: live loader, static Vulkan ABI symbol.
        let ptr = unsafe { dlsym(lib.0, c"vkGetInstanceProcAddr".as_ptr()) };

        if ptr.is_null() {
            return Err(Error::other("missing vkGetInstanceProcAddr"));
        }

        // SAFETY: dlsym resolved the exact named ABI above.
        Ok((lib, unsafe { std::mem::transmute::<Ptr, GetProc>(ptr) }))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: sole owner, all Vulkan objects destroyed first.
            unsafe {
                dlclose(self.0);
            }
        }
    }
}
