//! Environment the compositor needs for itself and must not pass on to the programs it
//! starts: a variable set by re-executing keeps its outer value in a second one, and a
//! child gets that value back.

use std::{ffi::OsString, os::unix::ffi::OsStrExt, process::Command};

/// A variable that can be overridden, and the one that keeps its outer value: empty when
/// it was unset, else [`SET`] and the value.
const OVERRIDDEN: [(&str, &str); 1] = [("VK_LOADER_LAYERS_DISABLE", "STILRA_OUTER_LAYERS_DISABLE")];
const SET: &str = "=";

/// Addressed to the compositor alone, by the launcher that started it.
const PRIVATE: [&str; 1] = ["STILRA_SESSION_READY"];

/// Sets `name` to `value` for `command`, the re-execution of this very program. Its own
/// children get the value `name` has now.
///
/// ```no_run
/// use std::{os::unix::process::CommandExt, process::Command};
///
/// let mut again = Command::new(std::env::current_exe()?);
/// stilra_sys_mapping::own_env::override_in_exec(&mut again, "VK_LOADER_LAYERS_DISABLE", "*");
/// let error = again.exec();
/// # Ok::<(), std::io::Error>(())
/// ```
///
/// # Panics
///
/// `name` has no variable that keeps its outer value.
pub fn override_in_exec(command: &mut Command, name: &str, value: &str) {
    let (_, outer) = OVERRIDDEN
        .iter()
        .find(|(overridden, _)| *overridden == name)
        .expect("a variable listed in OVERRIDDEN");
    let mut kept = OsString::new();

    if let Some(value) = std::env::var_os(name) {
        kept.push(SET);
        kept.push(value);
    }

    command.env(name, value).env(outer, kept);
}

/// Gives `command` the environment this process was started with.
pub(crate) fn restore_in_child(command: &mut Command) {
    for name in PRIVATE {
        command.env_remove(name);
    }

    for (name, outer) in OVERRIDDEN {
        let Some(kept) = std::env::var_os(outer) else {
            continue;
        };
        command.env_remove(outer);

        match kept.as_bytes().strip_prefix(SET.as_bytes()) {
            Some(value) => command.env(name, std::ffi::OsStr::from_bytes(value)),
            None => command.env_remove(name),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launchers_notice_ends_at_the_compositor() {
        let mut child = Command::new("true");
        child.env("STILRA_SESSION_READY", "1");
        restore_in_child(&mut child);
        assert_eq!(
            child.get_envs().collect::<Vec<_>>(),
            [("STILRA_SESSION_READY".as_ref(), None)]
        );
    }
}
