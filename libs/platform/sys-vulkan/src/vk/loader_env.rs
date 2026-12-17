//! Whether the environment may steer what the Vulkan loader, Mesa or the dynamic linker
//! load. A process holding a capability must not load code its caller chose, so the
//! compositor keeps `CAP_SYS_NICE` only when [`privileged_env_blocker`] finds nothing.
//!
//! The check is family-wide rather than a list of known variables: any `VK_*` (loader,
//! driver, layer and settings overrides), any Mesa, RADV, AMD, Intel, NVK, llvmpipe,
//! Gallium, GBM, EGL/GLX vendor, DRI, NVIDIA or Nouveau variable (`__GL_`, `__NV_`,
//! `NOUVEAU_`, `NAK_`; driver overrides, search paths, debug and
//! cache paths) and any `LD_*` blocks. The only exception is the layer switch-off that
//! the compositor sets itself before startup, `VK_LOADER_LAYERS_DISABLE=*`.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

/// Name prefixes of every variable family that can make a graphics library or the
/// dynamic linker load other code, or change where it reads cached code from.
const FAMILIES: [&str; 23] = [
    "VK_", "MESA_", "RADV_", "AMD_", "ACO_", "NIR_", "GALLIUM_", "LIBGL_", "LP_", "ANV_", "INTEL_",
    "NVK_", "GBM_", "EGL_", "__EGL_", "__GLX_", "DRI", "LD_", "ZINK_", "__GL_", "__NV_",
    "NOUVEAU_", "NAK_",
];

/// Variables that are allowed only with this exact value.
const ALLOWED: [(&str, &str); 1] = [("VK_LOADER_LAYERS_DISABLE", "*")];

/// The first variable that could change what the graphics stack loads, if any. The
/// caller then must not keep a capability; the name (never the value) is safe to log.
pub fn privileged_env_blocker<K, V>(vars: impl IntoIterator<Item = (K, V)>) -> Option<String>
where
    K: AsRef<OsStr>,
    V: AsRef<OsStr>,
{
    vars.into_iter().find_map(|(name, value)| {
        let (name, value) = (name.as_ref().as_bytes(), value.as_ref().as_bytes());

        let allowed = ALLOWED
            .iter()
            .any(|(key, only)| name == key.as_bytes() && value == only.as_bytes());
        let listed = super::loader_select::OVERRIDES
            .iter()
            .any(|key| name == key.as_bytes());
        let family = FAMILIES
            .iter()
            .any(|prefix| name.starts_with(prefix.as_bytes()));

        ((listed || family) && !allowed).then(|| String::from_utf8_lossy(name).into_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::privileged_env_blocker as blocker;

    fn one(name: &str, value: &str) -> Option<String> {
        blocker([(name, value)])
    }

    #[test]
    fn a_plain_session_environment_passes() {
        let session = [
            ("PATH", "/run/current-system/sw/bin"),
            ("HOME", "/home/alice"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ("XDG_CACHE_HOME", "/home/alice/.cache"),
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("STILRA_SESSION_READY", "1"),
            ("VK_LOADER_LAYERS_DISABLE", "*"),
        ];
        assert_eq!(blocker(session), None);
        assert_eq!(blocker(std::iter::empty::<(&str, &str)>()), None);
    }

    #[test]
    fn loader_driver_and_layer_overrides_block() {
        for key in super::super::loader_select::OVERRIDES {
            assert_eq!(one(key, "/tmp/evil.json").as_deref(), Some(key));
        }

        for key in [
            "VK_INSTANCE_LAYERS",
            "VK_LAYER_PATH",
            "VK_ADD_LAYER_PATH",
            "VK_IMPLICIT_LAYER_PATH",
            "VK_LOADER_LAYERS_ENABLE",
            "VK_LOADER_DEBUG",
        ] {
            assert_eq!(one(key, "x").as_deref(), Some(key));
        }
    }

    #[test]
    fn the_layer_switch_off_passes_only_with_its_own_value() {
        assert_eq!(one("VK_LOADER_LAYERS_DISABLE", "*"), None);
        assert!(one("VK_LOADER_LAYERS_DISABLE", "~implicit~").is_some());
        assert!(one("VK_LOADER_LAYERS_DISABLE", "").is_some());
    }

    #[test]
    fn mesa_driver_debug_cache_and_linker_variables_block() {
        for key in [
            "MESA_LOADER_DRIVER_OVERRIDE",
            "MESA_SHADER_CACHE_DIR",
            "MESA_VK_DEVICE_SELECT",
            "LIBGL_DRIVERS_PATH",
            "RADV_DEBUG",
            "RADV_PERFTEST",
            "AMD_DEBUG",
            "ACO_DEBUG",
            "GALLIUM_DRIVER",
            "LP_NUM_THREADS",
            "GBM_BACKENDS_PATH",
            "__EGL_VENDOR_LIBRARY_DIRS",
            "__GL_SHADER_DISK_CACHE_PATH",
            "__NV_PRIME_RENDER_OFFLOAD",
            "NOUVEAU_DEBUG",
            "NAK_DEBUG",
            "DRIRC_CONFIGDIR",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
        ] {
            assert_eq!(one(key, "/tmp/x").as_deref(), Some(key));
        }
    }

    #[test]
    fn the_first_blocker_is_named_and_values_never_leak() {
        let found = blocker([
            ("HOME", "/h"),
            ("VK_DRIVER_FILES", "secret"),
            ("LD_PRELOAD", "x"),
        ]);
        assert_eq!(found.as_deref(), Some("VK_DRIVER_FILES"));
    }

    #[test]
    fn non_utf8_names_are_still_checked() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let name = OsStr::from_bytes(b"VK_\xffPATH");
        assert!(blocker([(name, OsStr::new("x"))]).is_some());
    }
}
