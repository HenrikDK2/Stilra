use std::{io::Read, os::unix::net::UnixStream, path::Path, process::Command, time::Duration};

use super::{Health, Snapshot, members, neighbors, parse};
use stilra_sys::process_output::run_timeout;

const UNITS: [&str; 2] = ["zerotierone.service", "zerotier-one.service"];
const PROPERTIES: &str = "--property=LoadState,UnitFileState,ActiveState,WantedBy";

pub(super) trait Client {
    fn status(&mut self) -> Option<Vec<u8>>;
    fn directory(&mut self, network_id: &str) -> Option<Vec<u8>>;
    fn run(&mut self, program: &str, args: &[&str]) -> Option<Vec<u8>>;
}

pub(super) struct Local;

impl Client for Local {
    fn directory(&mut self, network_id: &str) -> Option<Vec<u8>> {
        let root = if stilra_sys::test_switch::ENABLED {
            let dir = stilra_sys::test_var!("WM_TEST_PANEL_ZEROTIER")?;
            let path = Path::new(&dir);
            path.is_absolute().then(|| path.join("members"))?
        } else {
            Path::new("/run/stilra-zerotier/members").to_owned()
        };
        members::read(&root, network_id)
    }

    fn status(&mut self) -> Option<Vec<u8>> {
        if stilra_sys::test_switch::ENABLED {
            return None;
        }
        read_status(UnixStream::connect("/run/stilra-zerotier.sock").ok()?)
    }

    fn run(&mut self, program: &str, args: &[&str]) -> Option<Vec<u8>> {
        let path = if stilra_sys::test_switch::ENABLED {
            // Journeys never contact the host service, even without fixtures.
            let dir = stilra_sys::test_var!("WM_TEST_PANEL_ZEROTIER")?;
            let dir = Path::new(&dir);
            dir.is_absolute().then(|| dir.join(program))?
        } else {
            [
                "/run/current-system/sw/bin",
                "/usr/bin",
                "/usr/local/bin",
                "/usr/sbin",
                "/bin",
            ]
            .iter()
            .map(|dir| Path::new(dir).join(program))
            .find(|path| path.is_file())?
        };
        let mut command = Command::new(path);
        command.args(args);
        let control = args.iter().any(|arg| matches!(*arg, "start" | "stop"));
        let timeout = Duration::from_secs(if control { 90 } else { 5 });
        let (status, data) = run_timeout(command, timeout, || false, 1_048_576).ok()?;
        status.success().then_some(data)
    }
}

pub(super) fn read_status(stream: UnixStream) -> Option<Vec<u8>> {
    const LIMIT: usize = 1_048_576;
    stream.set_read_timeout(Some(Duration::from_secs(6))).ok()?;
    let mut bytes = Vec::new();
    let size = stream.take(LIMIT as u64 + 1).read_to_end(&mut bytes).ok()?;
    (size <= LIMIT).then_some(bytes)
}

#[derive(Default)]
pub(super) struct Monitor {
    pub unit: Option<&'static str>,
    pub stopped: Option<&'static str>,
}

impl Monitor {
    pub fn read(&mut self, client: &mut impl Client) -> Snapshot {
        self.unit = None;
        for unit in UNITS {
            let Some(data) = client.run(
                "systemctl",
                &["--system", "--no-pager", "show", PROPERTIES, unit],
            ) else {
                continue;
            };
            let Ok(properties) = std::str::from_utf8(&data) else {
                continue;
            };
            let Some(health) = service(properties, self.stopped == Some(unit)) else {
                continue;
            };
            self.unit = Some(unit);
            let mut snapshot = Snapshot {
                visible: true,
                health,
                ..Snapshot::default()
            };
            if health == Health::Unknown {
                populate(client, &mut snapshot);
                members::attach(client, &mut snapshot);
                neighbors::attach(client, &mut snapshot);
            }
            return snapshot;
        }
        Snapshot::default()
    }
}

fn service(properties: &str, manually_stopped: bool) -> Option<Health> {
    let get = |key| properties.lines().find_map(|line| line.strip_prefix(key));
    if get("LoadState=")? != "loaded" {
        return None;
    }
    let health = match get("ActiveState=")? {
        "active" | "reloading" => Health::Unknown,
        "activating" => Health::Starting,
        "deactivating" => Health::Stopping,
        "failed" => Health::Failed,
        "inactive" => Health::Stopped,
        _ => return None,
    };
    // Declarative NixOS units can be attached directly to a boot target.
    let enabled = matches!(get("UnitFileState="), Some("enabled" | "enabled-runtime"))
        || get("WantedBy=").is_some_and(|targets| {
            targets.split_whitespace().any(|target| {
                matches!(
                    target,
                    "multi-user.target" | "graphical.target" | "default.target"
                )
            })
        });
    (enabled || manually_stopped || health.running() || health == Health::Stopping)
        .then_some(health)
}

fn populate(client: &mut impl Client, snapshot: &mut Snapshot) {
    let info = client
        .run("zerotier-cli", &["-j", "info"])
        .and_then(|bytes| parse::info(&bytes));
    if let Some((health, id)) = info {
        snapshot.health = health;
        snapshot.device_id = Some(id);
        if let Some(networks) = client
            .run("zerotier-cli", &["-j", "listnetworks"])
            .and_then(|bytes| parse::networks(&bytes, health))
        {
            snapshot.networks = networks;
            return;
        }
    }

    // Replace both readings together so a daemon restart cannot mix identities.
    if let Some((health, id, networks)) = client.status().and_then(|bytes| parse::status(&bytes)) {
        snapshot.health = health;
        snapshot.device_id = Some(id);
        snapshot.networks = networks;
        snapshot.read_only = true;
    } else if snapshot.device_id.is_some() {
        snapshot.error = Some("Couldn’t load ZeroTier networks.".into());
    } else {
        snapshot.error = Some("Check ZeroTier status permissions.".into());
    }
}
