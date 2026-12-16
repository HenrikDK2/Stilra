//! `--zerotier`: `systemctl` and `zerotier-cli` stand-ins in the directory the panel reads
//! through `WM_TEST_PANEL_ZEROTIER`, and the `stilra-fakes zerotier` process that owns the unit
//! on the system bus and rewrites their state files on a fixed script.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const SYSTEMCTL: &str = "#!/bin/sh\nd=$(dirname \"$0\")\ncase \"$*\" in\n  *\" show \"*) printf 'LoadState=loaded\\nUnitFileState=enabled\\nActiveState=%s\\nWantedBy=multi-user.target\\n' \"$(cat \"$d/active\")\" ;;\n  *) exit 0 ;;\nesac\n";
const CLI: &str = "#!/bin/sh\nd=$(dirname \"$0\")\ncase \"$*\" in\n  \"-j info\") cat \"$d/info.json\" ;;\n  \"-j listnetworks\") cat \"$d/networks.json\" ;;\n  join*) echo \"$*\" >> \"$d/joins\" ;;\n  *) exit 1 ;;\nesac\n";
const INFO: &str = "{\"address\":\"8056c2e21c\",\"online\":true}";
const NETWORKS: &str = "[{\"nwid\":\"8056c2e21c000001\",\"name\":\"Studio\",\"status\":\"OK\",\"assignedAddresses\":[\"10.42.0.12/24\"]}]";

/// Write the scripts and the starting state, so the panel's first read finds an active node.
pub(super) fn prepare(directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    for (name, text) in [
        ("active", "active"),
        ("info.json", INFO),
        ("networks.json", NETWORKS),
    ] {
        fs::write(directory.join(name), text)?;
    }
    for (name, text) in [("systemctl", SYSTEMCTL), ("zerotier-cli", CLI)] {
        let path = directory.join(name);
        fs::write(&path, text)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn the_stand_ins_print_what_the_panel_parses() {
        let scratch = crate::fixture_io::Scratch::new("zerotier-").unwrap();
        prepare(scratch.path()).unwrap();
        let run = |program: &str, args: &[&str]| {
            let output = Command::new(scratch.path().join(program))
                .args(args)
                .output()
                .unwrap();
            String::from_utf8(output.stdout).unwrap()
        };

        let show = run(
            "systemctl",
            &[
                "--system",
                "--no-pager",
                "show",
                "--property=LoadState,ActiveState",
                "zerotierone.service",
            ],
        );
        assert!(show.contains("LoadState=loaded\n") && show.contains("ActiveState=active\n"));
        assert_eq!(run("zerotier-cli", &["-j", "info"]), INFO);
        assert_eq!(run("zerotier-cli", &["-j", "listnetworks"]), NETWORKS);

        fs::write(scratch.path().join("active"), "inactive").unwrap();
        assert!(run("systemctl", &["--system", "show", "x"]).contains("ActiveState=inactive"));
    }
}
