//! Hides the user's files from Mesa while `CAP_SYS_NICE` is held.
//!
//! Mesa reads `$HOME/.drirc` and its shader cache under `$XDG_CACHE_HOME`, else the
//! passwd home directory. [`hide`] unsets `HOME`, `XDG_CONFIG_HOME` and `XDG_CACHE_HOME`
//! and sets `MESA_SHADER_CACHE_DISABLE=true` and `__GL_SHADER_DISK_CACHE=0`, so the privileged device open reads neither;
//! [`Hidden::restore`] puts every value back once the capability is dropped.

use std::ffi::OsString;

const USER_PATHS: [&str; 3] = ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"];
/// Variables that switch off a driver's disk shader cache, with the value that does it:
/// Mesa's, and the proprietary NVIDIA driver's.
const NO_CACHE: [(&str, &str); 2] = [
    ("MESA_SHADER_CACHE_DISABLE", "true"),
    ("__GL_SHADER_DISK_CACHE", "0"),
];

/// The values [`hide`] replaced.
#[must_use = "restore the environment after the drop"]
pub struct Hidden(Vec<(&'static str, Option<OsString>)>);

/// Hides the user paths Mesa reads.
///
/// Call it only before any graphics-stack thread exists: every other thread must be a Rust
/// thread, which reads the environment under std's lock.
pub fn hide() -> Hidden {
    let saved = USER_PATHS
        .into_iter()
        .chain(NO_CACHE.map(|(name, _)| name))
        .map(|name| (name, std::env::var_os(name)))
        .collect();

    for name in USER_PATHS {
        // SAFETY: per the contract above, no thread reads the environment outside std's lock.
        unsafe { std::env::remove_var(name) };
    }
    for (name, value) in NO_CACHE {
        // SAFETY: as above.
        unsafe { std::env::set_var(name, value) };
    }

    Hidden(saved)
}

impl Hidden {
    /// Restores the hidden values, after the drop; Mesa's threads are idle by then and
    /// read none of these variables after device creation.
    pub fn restore(self) {
        for (name, value) in self.0 {
            match value {
                // SAFETY: see `hide`; Mesa reads these only while creating the device.
                Some(value) => unsafe { std::env::set_var(name, value) },
                // SAFETY: as above.
                None => unsafe { std::env::remove_var(name) },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::hide;

    #[test]
    fn hide_disables_both_shader_disk_caches_and_restore_puts_them_back() {
        // SAFETY: the only test touching these variables; no other thread reads them.
        unsafe { std::env::set_var("__GL_SHADER_DISK_CACHE", "1") };
        // SAFETY: as above.
        unsafe { std::env::remove_var("MESA_SHADER_CACHE_DISABLE") };

        let hidden = hide();
        assert_eq!(
            std::env::var("MESA_SHADER_CACHE_DISABLE").as_deref(),
            Ok("true")
        );
        assert_eq!(std::env::var("__GL_SHADER_DISK_CACHE").as_deref(), Ok("0"));

        hidden.restore();
        assert_eq!(std::env::var("__GL_SHADER_DISK_CACHE").as_deref(), Ok("1"));
        assert!(std::env::var_os("MESA_SHADER_CACHE_DISABLE").is_none());
    }
}
