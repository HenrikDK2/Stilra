use super::{DevT, ffi::*};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::io::{Error, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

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

        Self::load(c"libvulkan.so.1", c"vkGetInstanceProcAddr")
    }

    /// Loads a driver for exclusive, per-instance discovery. Explicit loader
    /// overrides always take the regular enumeration path.
    pub fn driver(render_node: DevT) -> std::result::Result<(Self, GetProc), String> {
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            return Err("loader layers not disabled".into());
        }

        let overrides = [
            "VK_DRIVER_FILES",
            "VK_ICD_FILENAMES",
            "VK_ADD_DRIVER_FILES",
            "VK_LOADER_DRIVERS_SELECT",
            "VK_LOADER_DRIVERS_DISABLE",
            "VK_LOADER_DRIVER_ID_FILTER",
            "VK_LOADER_SETTINGS_PATH",
        ];

        if let Some(key) = overrides.iter().find(|key| std::env::var_os(key).is_some()) {
            return Err(format!("{key} is set"));
        }

        let driver = if render_node == 0 {
            "lvp"
        } else {
            let (major, minor) = super::instance::device_numbers(render_node);
            let link = format!("/sys/dev/char/{major}:{minor}/device/driver");
            let kernel = fs::read_link(&link).map_err(|error| format!("{link}: {error}"))?;
            let kernel = kernel
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");

            match kernel {
                "amdgpu" => "radeon",
                "i915" | "xe" => "intel",
                "nouveau" => "nouveau",
                "nvidia" => "nvidia",
                other => return Err(format!("no ICD mapping for kernel driver {other:?}")),
            }
        };

        let path =
            driver_library(driver).ok_or_else(|| format!("no usable {driver} ICD manifest"))?;
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;

        Self::load(&path, c"vk_icdGetInstanceProcAddr").map_err(|error| error.to_string())
    }

    fn load(path: &CStr, symbol: &CStr) -> Result<(Self, GetProc)> {
        // SAFETY: NUL-terminated library name, handle retained through all calls.
        let lib = Self(unsafe { dlopen(path.as_ptr(), RTLD_NOW) });

        if lib.0.is_null() {
            return Err(Error::other(format!(
                "could not load {}",
                path.to_string_lossy()
            )));
        }

        // SAFETY: live library and one of the two equivalent Vulkan lookup ABIs.
        let ptr = unsafe { dlsym(lib.0, symbol.as_ptr()) };

        if ptr.is_null() {
            return Err(Error::other(format!(
                "missing {}",
                symbol.to_string_lossy()
            )));
        }

        // SAFETY: dlsym resolved the exact named ABI above.
        Ok((lib, unsafe { std::mem::transmute::<Ptr, GetProc>(ptr) }))
    }
}

/// Recognizes the plain library paths used by system ICD manifests. Leave
/// unusual manifests (including escaped paths) to the system Vulkan loader.
fn driver_library(driver: &str) -> Option<PathBuf> {
    let directories = [
        "/run/opengl-driver/share/vulkan/icd.d",
        "/usr/share/vulkan/icd.d",
        "/usr/local/share/vulkan/icd.d",
        "/etc/vulkan/icd.d",
    ];

    for directory in directories.map(Path::new) {
        for suffix in [".x86_64.json", ".json"] {
            let manifest = directory.join(format!("{driver}_icd{suffix}"));
            let Ok(json) = fs::read_to_string(manifest) else {
                continue;
            };

            let library = json.split_once(r#""library_path""#)?.1.trim_start();
            let library = library.strip_prefix(':')?.trim_start().strip_prefix('"')?;
            let (path, _) = library.split_once('"')?;

            if path.is_empty() || path.contains('\\') || path.chars().any(char::is_control) {
                return None;
            }

            return Some(if path.contains('/') {
                directory.join(path)
            } else {
                PathBuf::from(path)
            });
        }
    }

    None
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
