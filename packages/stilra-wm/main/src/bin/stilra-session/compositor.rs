//! Which compositor binary the desktop session starts.
//!
//! NixOS installs `/run/wrappers/bin/stilra-wm` (nix/modules/nixos.nix), which grants the
//! compositor `CAP_SYS_NICE` for its HIGH-priority Vulkan queue. Only this session path
//! prefers it; the greeter's compositor is started by greetd from the store. Without the
//! wrapper the store sibling starts on the default queue priority. A present wrapper that
//! fails to exec is an error: the session never silently falls back past it.
use std::io;
use std::path::{Path, PathBuf};

/// The NixOS security wrapper's constant path.
pub const WRAPPER: &str = "/run/wrappers/bin/stilra-wm";

/// The compositor to exec, and whether it is the capability wrapper.
pub struct Compositor {
    pub path: PathBuf,
    pub wrapper: bool,
}

impl Compositor {
    pub fn resolve() -> io::Result<Self> {
        let sibling = std::env::current_exe()?.with_file_name("stilra-wm");
        Ok(choose(Path::new(WRAPPER), sibling))
    }

    pub fn variant(&self) -> &'static str {
        if self.wrapper { "wrapper" } else { "store" }
    }

    /// The spawn error to report, with which binary failed.
    pub fn failed(&self, error: io::Error) -> io::Error {
        stilra_log::error!(
            "startup",
            binary = self.path.display(),
            variant = self.variant(),
            "cannot start compositor: {error}"
        );
        io::Error::new(error.kind(), format!("{}: {error}", self.path.display()))
    }
}

/// The wrapper when it exists, even as a dangling link (its exec then fails loudly),
/// else the store sibling.
fn choose(wrapper: &Path, sibling: PathBuf) -> Compositor {
    match wrapper.symlink_metadata() {
        Ok(_) => Compositor {
            path: wrapper.to_owned(),
            wrapper: true,
        },
        Err(_) => Compositor {
            path: sibling,
            wrapper: false,
        },
    }
}

#[cfg(test)]
#[path = "compositor/tests.rs"]
mod tests;
