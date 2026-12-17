//! Hides the user's files from Mesa while `CAP_SYS_NICE` is held.
//!
//! Mesa reads `$HOME/.drirc` and its shader cache under `$XDG_CACHE_HOME`, else the
//! passwd home directory. [`hide`] unsets `HOME`, `XDG_CONFIG_HOME` and `XDG_CACHE_HOME`
//! and sets `MESA_SHADER_CACHE_DISABLE=true`, so the privileged device open reads neither;
//! [`Hidden::restore`] puts every value back once the capability is dropped.

use std::ffi::OsString;

const USER_PATHS: [&str; 3] = ["HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"];
const NO_CACHE: &str = "MESA_SHADER_CACHE_DISABLE";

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
        .chain([NO_CACHE])
        .map(|name| (name, std::env::var_os(name)))
        .collect();

    for name in USER_PATHS {
        // SAFETY: per the contract above, no thread reads the environment outside std's lock.
        unsafe { std::env::remove_var(name) };
    }
    // SAFETY: as above.
    unsafe { std::env::set_var(NO_CACHE, "true") };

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
