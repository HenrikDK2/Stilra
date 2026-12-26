//! A ZeroTier host for the stress run: the `org.freedesktop.systemd1` unit the panel watches on
//! the system bus, plus the state files its `systemctl` and `zerotier-cli` stand-ins print.
//!
//! A fixed script moves the unit through its states and the node through join, configuration,
//! denial and leave. Each step writes the files, atomically, and a unit change also signals
//! `PropertiesChanged` like systemd. The panel reads the networks only while its popup is open.

use crate::bus::{Peer, Woke};
use crate::value::{properties, string, strings};
use std::fs;
use std::io::Result;
use std::path::Path;
use std::time::Duration;
use stilra_dbus::{Kind, Message, Value};
use stilra_sys::time::monotonic_ns;

pub const NAME: &str = "org.freedesktop.systemd1";
/// The object path systemd gives `zerotierone.service`.
pub const UNIT: &str = "/org/freedesktop/systemd1/unit/zerotierone_2eservice";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const UNIT_INTERFACE: &str = "org.freedesktop.systemd1.Unit";

/// `(id, name, status, address)` of one joined network.
pub type Network = (&'static str, &'static str, &'static str, &'static str);

const STUDIO: Network = ("8056c2e21c000001", "Studio", "OK", "10.42.0.12/24");
const LAB: Network = ("8056c2e21c000002", "Lab", "OK", "10.43.0.7/24");

/// One state of the host: the unit's `ActiveState` and the joined networks.
pub struct Step {
    pub active: &'static str,
    pub networks: Vec<Network>,
}

/// The repeating script. Network steps change files only; unit steps also signal.
pub fn script() -> Vec<Step> {
    let lab = |status| {
        (
            LAB.0,
            LAB.1,
            status,
            if status == "OK" { LAB.3 } else { "" },
        )
    };
    let denied = (STUDIO.0, STUDIO.1, "ACCESS_DENIED", "");
    let step = |active, networks| Step { active, networks };

    vec![
        step("active", vec![STUDIO]),
        step("active", vec![STUDIO, lab("REQUESTING_CONFIGURATION")]),
        step("active", vec![STUDIO, lab("OK")]),
        step("active", vec![denied, lab("OK")]),
        step("active", vec![STUDIO]),
        step("deactivating", vec![]),
        step("inactive", vec![]),
        step("activating", vec![]),
        step("active", vec![STUDIO]),
    ]
}

/// `zerotier-cli -j listnetworks` output.
pub fn networks_json(networks: &[Network]) -> String {
    let items: Vec<String> = networks
        .iter()
        .map(|(id, name, status, address)| {
            let addresses = if address.is_empty() {
                String::new()
            } else {
                format!("\"{address}\"")
            };
            format!(
                "{{\"nwid\":\"{id}\",\"name\":\"{name}\",\"status\":\"{status}\",\
                 \"assignedAddresses\":[{addresses}]}}"
            )
        })
        .collect();

    format!("[{}]", items.join(","))
}

/// Replace `name` in `directory` so a reader never sees half a file.
pub fn write_atomic(directory: &Path, name: &str, text: &str) -> Result<()> {
    let temporary = directory.join(format!(".{name}.tmp"));
    fs::write(&temporary, text)?;
    fs::rename(temporary, directory.join(name))
}

fn unit_properties(active: &str) -> Value {
    properties([
        ("LoadState", string("loaded")),
        ("UnitFileState", string("enabled")),
        ("ActiveState", string(active)),
        ("WantedBy", strings(["multi-user.target"])),
    ])
}

fn changed(active: &str) -> Message {
    Message::signal(
        UNIT,
        PROPERTIES,
        "PropertiesChanged",
        vec![
            string(UNIT_INTERFACE),
            properties([("ActiveState", string(active))]),
            strings([]),
        ],
    )
}

/// Answer one call: the unit's properties, or an empty return for `Subscribe` and the rest.
pub fn answer(call: &Message, active: &str) -> Message {
    if call.member.as_deref() == Some("GetAll") && call.path.as_deref() == Some(UNIT) {
        call.reply(vec![unit_properties(active)])
    } else {
        call.reply(vec![])
    }
}

/// Serve the unit on the bus at `address`, stepping the script every `period` until killed.
/// The caller prints readiness through `ready`.
pub fn serve(
    address: &str,
    directory: &Path,
    period: Duration,
    ready: impl FnOnce(),
) -> Result<()> {
    if period.is_zero() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut peer = Peer::connect(address)?;
    peer.claim(NAME)?;
    ready();
    let steps = script();
    let mut active = "active";
    let period_ns = u64::try_from(period.as_nanos()).unwrap_or(u64::MAX);
    let mut next = monotonic_ns().saturating_add(period_ns);
    let mut index = 0;

    loop {
        let wait = Duration::from_nanos(next.saturating_sub(monotonic_ns()));

        if peer.wait(None, Some(wait))? == Woke::Bus {
            while let Some(message) = peer.take_pending() {
                if message.kind == Kind::Call {
                    peer.send(answer(&message, active))?;
                }
            }
        }

        if monotonic_ns() < next {
            continue;
        }

        index = (index + 1) % steps.len();
        let step = &steps[index];
        write_atomic(directory, "networks.json", &networks_json(&step.networks))?;
        write_atomic(directory, "active", step.active)?;

        if step.active != active {
            active = step.active;
            peer.send(changed(active))?;
        }

        next = next.saturating_add(period_ns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_cycles_through_every_unit_state_and_ends_where_it_starts() {
        let steps = script();
        let states: Vec<_> = steps.iter().map(|step| step.active).collect();

        for state in ["active", "deactivating", "inactive", "activating"] {
            assert!(states.contains(&state), "{state}");
        }
        assert_eq!(states.first(), states.last());
        assert_eq!(steps[0].networks, steps[steps.len() - 1].networks);
    }

    #[test]
    fn networks_render_as_the_cli_prints_them() {
        let json = networks_json(&[STUDIO, ("8056c2e21c000003", "Lab", "NOT_FOUND", "")]);

        assert_eq!(
            json,
            "[{\"nwid\":\"8056c2e21c000001\",\"name\":\"Studio\",\"status\":\"OK\",\
             \"assignedAddresses\":[\"10.42.0.12/24\"]},\
             {\"nwid\":\"8056c2e21c000003\",\"name\":\"Lab\",\"status\":\"NOT_FOUND\",\
             \"assignedAddresses\":[]}]"
        );
        assert_eq!(networks_json(&[]), "[]");
    }

    #[test]
    fn only_the_unit_properties_call_gets_properties() {
        let mut call = Message::call(
            NAME,
            UNIT,
            PROPERTIES,
            "GetAll",
            vec![string(UNIT_INTERFACE)],
        );
        call.serial = 7;

        assert_eq!(answer(&call, "inactive").reply_serial, Some(7));
        assert_eq!(answer(&call, "inactive").body.len(), 1);

        call.member = Some("Subscribe".into());
        assert!(answer(&call, "inactive").body.is_empty());
    }

    #[test]
    fn writes_replace_files_whole() {
        let sandbox = stilra_test::Sandbox::new("zerotier-fake");
        let directory = sandbox.path();
        write_atomic(directory, "active", "inactive").unwrap();
        write_atomic(directory, "active", "active").unwrap();

        assert_eq!(
            fs::read_to_string(directory.join("active")).unwrap(),
            "active"
        );
        assert!(!directory.join(".active.tmp").exists());
    }
}

#[test]
fn disarmed_period_is_rejected_before_connection() {
    let e = serve("missing", Path::new("/"), Duration::ZERO, || {}).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
}
