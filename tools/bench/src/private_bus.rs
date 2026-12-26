//! A private D-Bus daemon with a permissive policy, shared by every bench that needs its own bus.

use crate::common::Result;
use crate::common::rx::re;
use crate::fixture_io::wait_match;
use std::fs;
use std::path::Path;
use std::process::{Child, Command};
use std::time::Duration;

const BUS_POLICY: &str = "<allow send_destination=\"*\" eavesdrop=\"true\"/>\n\
<allow eavesdrop=\"true\"/><allow own=\"*\"/>";

/// A private session bus daemon, killed on drop.
pub(crate) struct Bus {
    daemon: Child,
}

impl Bus {
    pub(crate) fn pid(&self) -> u32 {
        self.daemon.id()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Start the daemon with the permissive policy; returns it with its address once it is ready.
pub(crate) fn private_bus(directory: &Path) -> Result<(Bus, String)> {
    let address = format!("unix:path={}", directory.join("bus").display());
    let config = directory.join("bus.conf");
    let text = format!(
        "<busconfig><type>session</type><listen>{}</listen><auth>EXTERNAL</auth>\
         <policy context=\"default\">{BUS_POLICY}</policy></busconfig>",
        escape(&address)
    );
    fs::write(&config, text).map_err(|e| e.to_string())?;
    let log = directory.join("dbus.stdout");
    let stdout = fs::File::create(&log).map_err(|error| format!("{}: {error}", log.display()))?;
    let daemon = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address=1"])
        .arg(format!("--address={address}"))
        .stdout(stdout)
        .spawn()
        .map_err(|e| format!("dbus-daemon: {e}"))?;
    let mut bus = Bus { daemon };
    let ready = wait_match(&log, &mut bus.daemon, re("^unix:"), Duration::from_secs(15))?;
    Ok((bus, ready.trim().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_address_characters_are_xml_escaped() {
        assert_eq!(escape("unix:path=/a&b<c>"), "unix:path=/a&amp;b&lt;c&gt;");
    }
}
