use super::{DevT, ffi::*, loader_select};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::io::{Error, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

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

/// Failure while locating or loading a direct Vulkan ICD driver.
#[derive(Debug)]
pub(super) enum DriverLoadError {
    LayersEnabled,
    ReadDriverLink { path: String, source: Error },
    UnmappedKernelDriver(String),
    NoManifest(&'static str),
    Blocked(String),
    InvalidPath(std::ffi::NulError),
    Load(Error),
}

impl std::fmt::Display for DriverLoadError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LayersEnabled => out.write_str("loader layers not disabled"),
            Self::ReadDriverLink { path, source } => write!(out, "{path}: {source}"),
            Self::UnmappedKernelDriver(driver) => {
                write!(out, "no ICD mapping for kernel driver {driver:?}")
            }
            Self::NoManifest(driver) => write!(out, "no usable {driver} ICD manifest"),
            Self::Blocked(reason) => out.write_str(reason),
            Self::InvalidPath(source) => write!(out, "{source}"),
            Self::Load(source) => write!(out, "{source}"),
        }
    }
}

impl std::error::Error for DriverLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadDriverLink { source, .. } | Self::Load(source) => Some(source),
            Self::InvalidPath(source) => Some(source),
            Self::LayersEnabled
            | Self::UnmappedKernelDriver(_)
            | Self::NoManifest(_)
            | Self::Blocked(_) => None,
        }
    }
}

impl Library {
    /// Loads `libvulkan.so.1` and returns it with `vkGetInstanceProcAddr`.
    /// Fails unless implicit layers were disabled at process start.
    pub fn open() -> Result<(Self, GetProc)> {
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            return Err(Error::other(
                "set VK_LOADER_LAYERS_DISABLE=* before process startup",
            ));
        }

        Self::load(c"libvulkan.so.1", c"vkGetInstanceProcAddr").or_else(|error| {
            // The package records the loader's store path at build time. It sets no
            // LD_LIBRARY_PATH: programs the compositor starts would inherit it.
            match option_env!("STILRA_VULKAN_LOADER").and_then(|path| CString::new(path).ok()) {
                Some(path) => Self::load(&path, c"vkGetInstanceProcAddr"),
                None => Err(error),
            }
        })
    }

    /// Loads a driver for exclusive, per-instance discovery. Explicit loader
    /// overrides always take the regular enumeration path.
    pub(super) fn driver(
        render_node: DevT,
    ) -> std::result::Result<(Self, GetProc), DriverLoadError> {
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            return Err(DriverLoadError::LayersEnabled);
        }

        let driver = if render_node == 0 {
            "lvp"
        } else {
            let [major, minor] = stilra_sys::device_number(render_node);
            let link = format!("/sys/dev/char/{major}:{minor}/device/driver");
            let kernel = fs::read_link(&link)
                .map_err(|source| DriverLoadError::ReadDriverLink { path: link, source })?;
            let kernel = kernel
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");

            match kernel {
                "amdgpu" => "radeon",
                "i915" | "xe" => "intel",
                "nouveau" => "nouveau",
                "nvidia" => "nvidia",
                other => return Err(DriverLoadError::UnmappedKernelDriver(other.to_owned())),
            }
        };

        let (manifest, path) = loader_select::find(&DIRECTORIES.map(Path::new), driver)
            .ok_or(DriverLoadError::NoManifest(driver))?;

        if let Some(reason) = loader_select::blocked(|key| std::env::var(key).ok(), &manifest) {
            return Err(DriverLoadError::Blocked(reason));
        }

        let path =
            CString::new(path.as_os_str().as_bytes()).map_err(DriverLoadError::InvalidPath)?;

        Self::load(&path, c"vk_icdGetInstanceProcAddr").map_err(DriverLoadError::Load)
    }

    /// Agrees on the loader-ICD interface version with a driver used without the loader
    /// (`Instance::open_icd`). We act as a loader of interface version 5; drivers without
    /// the entry point predate negotiation and are refused.
    pub fn negotiate(&self) -> Result<u32> {
        type Negotiate = unsafe extern "system" fn(*mut u32) -> i32;
        // SAFETY: live library handle and a NUL-terminated symbol name.
        let ptr = unsafe { dlsym(self.0, c"vk_icdNegotiateLoaderICDInterfaceVersion".as_ptr()) };

        if ptr.is_null() {
            return Err(Error::other("driver cannot negotiate its loader interface"));
        }

        // SAFETY: dlsym resolved the Vulkan loader-ICD negotiation entry point.
        let negotiate = unsafe { std::mem::transmute::<Ptr, Negotiate>(ptr) };
        let mut version = 5;
        // SAFETY: the entry point reads and writes one u32.
        let result = unsafe { negotiate(&mut version) };

        if result != 0 || version < 2 {
            return Err(Error::other(format!(
                "driver loader interface negotiation failed: result {result}, version {version}"
            )));
        }

        Ok(version)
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

/// System ICD manifest directories, searched in order.
const DIRECTORIES: [&str; 4] = [
    "/run/opengl-driver/share/vulkan/icd.d",
    "/usr/share/vulkan/icd.d",
    "/usr/local/share/vulkan/icd.d",
    "/etc/vulkan/icd.d",
];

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
