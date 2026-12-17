//! Which compositor binary the desktop session starts.
//!
//! NixOS installs `/run/wrappers/bin/stilra-wm` (nix/modules/nixos.nix), which grants the
//! compositor `CAP_SYS_NICE` for its HIGH-priority Vulkan queue. Only this session path
//! prefers it; the greeter's compositor is started by greetd from the store. Without the
//! wrapper the store sibling starts on the default queue priority. The wrapper is executable
//! only by root and its group (`users` by default); a user outside it starts the store
//! sibling, logged. A present wrapper this user may run but that fails to exec is an error:
//! the session never silently falls back past it.
use std::io;
use std::os::unix::fs::MetadataExt;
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
        let identity = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| Identity::parse(&status));
        Ok(choose(Path::new(WRAPPER), sibling, identity))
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

/// The effective user and every group of this process.
pub(super) struct Identity {
    uid: u32,
    groups: Vec<u32>,
}

impl Identity {
    /// From `/proc/self/status`: effective `Uid`, effective `Gid` and `Groups`.
    pub(super) fn parse(status: &str) -> Option<Self> {
        let field = |name: &str| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        };
        let effective = |name: &str| field(name)?.split_whitespace().nth(1)?.parse().ok();
        let mut groups: Vec<u32> = field("Groups")?
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        groups.push(effective("Gid")?);

        Some(Self {
            uid: effective("Uid")?,
            groups,
        })
    }

    /// Whether exec permission bits let this identity run a file with `mode`, `owner`, `group`.
    pub(super) fn may_execute(&self, mode: u32, owner: u32, group: u32) -> bool {
        let bits = if self.uid == 0 {
            0o111
        } else if self.uid == owner {
            0o100
        } else if self.groups.contains(&group) {
            0o010
        } else {
            0o001
        };

        mode & bits != 0
    }
}

/// The wrapper when it exists, even as a dangling link (its exec then fails loudly), unless
/// its permission bits shut this user out; else the store sibling. An unknown identity
/// tries the wrapper.
fn choose(wrapper: &Path, sibling: PathBuf, identity: Option<Identity>) -> Compositor {
    let shut_out = |identity: &Identity| {
        wrapper
            .metadata()
            .is_ok_and(|file| !identity.may_execute(file.mode(), file.uid(), file.gid()))
    };

    match wrapper.symlink_metadata() {
        Ok(_) if !identity.as_ref().is_some_and(shut_out) => Compositor {
            path: wrapper.to_owned(),
            wrapper: true,
        },
        Ok(_) => {
            stilra_log::info!(
                "startup",
                binary = wrapper.display(),
                "this user may not run the capability wrapper; starting the store compositor"
            );
            Compositor {
                path: sibling,
                wrapper: false,
            }
        }
        Err(_) => Compositor {
            path: sibling,
            wrapper: false,
        },
    }
}

#[cfg(test)]
#[path = "compositor/tests.rs"]
mod tests;
