use super::{
    local::{Client, Monitor},
    *,
};

const ID: &str = "8056c2e21c000001";
const NETWORKS:&[u8] = br#"[{"nwid":"8056c2e21c000001","status":"OK","name":"Studio","assignedAddresses":["10.42.0.12/24","fd00::a/64"]}]"#;

struct Fixture {
    state: &'static str,
    enabled: &'static str,
    allow: bool,
    info: Option<&'static [u8]>,
    status: Option<&'static [u8]>,
    networks: Option<&'static [u8]>,
    directory: Option<&'static [u8]>,
    joined: Vec<String>,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            state: "active",
            enabled: "enabled",
            allow: true,
            info: Some(br#"{"address":"8056c2e21c","online":true}"#),
            status: None,
            networks: Some(NETWORKS),
            directory: None,
            joined: vec![],
        }
    }
}

impl Client for Fixture {
    fn directory(&mut self, network_id: &str) -> Option<Vec<u8>> {
        assert_eq!(network_id, ID);
        self.directory.map(<[u8]>::to_vec)
    }

    fn status(&mut self) -> Option<Vec<u8>> {
        assert!(self.info.is_none() || self.networks.is_none());
        self.status.map(<[u8]>::to_vec)
    }

    fn run(&mut self, program: &str, args: &[&str]) -> Option<Vec<u8>> {
        match (program, args) {
            ("systemctl", ["--system", "--no-pager", "show", _, unit]) => {
                if *unit != "zerotier-one.service" {
                    return None;
                }
                Some(
                    format!(
                        "LoadState=loaded\nUnitFileState={}\nActiveState={}\n",
                        self.enabled, self.state
                    )
                    .into_bytes(),
                )
            }
            ("systemctl", ["--system", "--no-pager", action, "zerotier-one.service"]) => {
                assert!(matches!(*action, "start" | "stop"));
                if !self.allow {
                    return None;
                }
                self.state = if *action == "start" {
                    "active"
                } else {
                    "inactive"
                };
                Some(vec![])
            }
            ("zerotier-cli", ["-j", "info"]) => self.info.map(<[u8]>::to_vec),
            ("zerotier-cli", ["-j", "listnetworks"]) => self.networks.map(<[u8]>::to_vec),
            ("zerotier-cli", ["join", id]) => {
                self.joined.push((*id).into());
                self.allow.then(Vec::new)
            }
            _ => panic!("unexpected local command"),
        }
    }
}

#[test]
fn visibility_tracks_installation_and_enablement() {
    let mut monitor = Monitor::default();
    let mut client = Fixture {
        state: "inactive",
        enabled: "disabled",
        ..Fixture::default()
    };
    assert!(!monitor.read(&mut client).visible);
    client.enabled = "enabled";
    let view = monitor.read(&mut client);
    assert!(view.visible);
    assert_eq!(view.health, Health::Stopped);
    client.enabled = "static\nWantedBy=multi-user.target";
    assert!(monitor.read(&mut client).visible);
}

#[test]
fn stop_and_restart_keep_disabled_unit_visible_without_modifying_boot() {
    let mut monitor = Monitor::default();
    let mut client = Fixture {
        enabled: "disabled",
        ..Fixture::default()
    };
    let mut current = monitor.read(&mut client);
    for (command, pending, done) in [
        (Command::Stop, Health::Stopping, Health::Stopped),
        (Command::Start, Health::Starting, Health::Online),
    ] {
        let mut updates = vec![];
        current = monitor
            .execute(&mut client, &current, command.clone(), &mut |s| {
                assert!(s.reply.is_none());
                updates.push(s.health);
                true
            })
            .unwrap();
        assert_eq!(updates, [pending]);
        assert_eq!(current.reply, Some(command));
        assert_eq!(current.health, done);
        assert!(current.visible);
        assert!(monitor.read(&mut client).visible);
        assert_eq!(client.enabled, "disabled");
    }
}

#[test]
fn rejected_actions_do_not_change_real_state_or_report_success() {
    let mut monitor = Monitor::default();
    let mut client = Fixture {
        allow: false,
        ..Fixture::default()
    };
    for action in [Command::Stop, Command::Join(ID.into())] {
        let current = monitor.read(&mut client);
        let next = monitor
            .execute(&mut client, &current, action, &mut |_| true)
            .unwrap();
        assert_eq!(next.health, Health::Online);
        assert!(next.error.is_some());
    }
    client.state = "inactive";
    let current = monitor.read(&mut client);
    let next = monitor
        .execute(&mut client, &current, Command::Start, &mut |_| true)
        .unwrap();
    assert_eq!(next.health, Health::Stopped);
    assert!(next.error.is_some());
}

#[test]
fn join_only_passes_an_exact_hex_id_to_the_cli() {
    let mut monitor = Monitor::default();
    let mut client = Fixture::default();
    let current = monitor.read(&mut client);
    for id in [
        "",
        "8056c2e21c00000",
        "-056c2e21c000001",
        "8056c2e21c000001 ",
        "8056c2e21c00000Z",
        ID,
    ] {
        let reply = monitor
            .execute(&mut client, &current, Command::Join(id.into()), &mut |_| {
                true
            })
            .unwrap();
        assert_eq!(reply.error.is_none(), id == ID);
    }
    assert_eq!(client.joined, [ID]);
}

#[test]
fn network_membership_is_distinct_from_device_health() {
    let mut monitor = Monitor::default();
    let mut client = Fixture::default();
    let online = monitor.read(&mut client);
    assert_eq!(online.device_id.as_deref(), Some("8056c2e21c"));
    let network = &online.networks[0];
    assert!(network.connected);
    assert_eq!(network.status, "Authorized");
    assert_eq!(network.addresses, ["10.42.0.12", "fd00::a"]);
    assert_eq!(network.devices, None);
    client.info = Some(br#"{"address":"8056c2e21c","online":false}"#);
    let offline = monitor.read(&mut client);
    assert_eq!(offline.health, Health::Offline);
    assert!(!offline.networks[0].connected);
    assert_eq!(offline.networks[0].status, "Authorized");
    client.info = None;
    let unknown = monitor.read(&mut client);
    assert_eq!(unknown.health, Health::Unknown);
    assert!(unknown.health.running());
    assert!(unknown.networks.is_empty());
    assert!(unknown.error.is_some());
}

#[test]
fn incomplete_or_denied_data_is_not_connected() {
    assert!(parse::info(br#"{"address":"8056c2e21c"}"#).is_none());
    assert!(parse::networks(b"{}", Health::Online).is_none());
    assert!(parse::networks(b"[", Health::Online).is_none());
    let data = br#"[{"id":"8056c2e21c000001","status":"ACCESS_DENIED"}]"#;
    let networks = parse::networks(data, Health::Online).unwrap();
    assert_eq!(networks[0].status, "Access denied");
    assert!(!networks[0].connected);
}

#[test]
fn restricted_cli_uses_read_only_snapshot_until_access_changes() {
    let mut monitor = Monitor::default();
    let mut client = Fixture {
        info: None,
        status: Some(
            br#"{"info":{"address":"8056c2e21c","online":true},
            "networks":[{"nwid":"8056c2e21c000001","status":"OK","name":"Studio",
            "assignedAddresses":["10.42.0.12/24"]}]}"#,
        ),
        ..Fixture::default()
    };
    let view = monitor.read(&mut client);
    assert!(view.read_only);
    assert_eq!(view.health, Health::Online);
    assert_eq!(view.device_id.as_deref(), Some("8056c2e21c"));
    assert!(view.networks[0].connected);
    assert_eq!(view.networks[0].addresses, ["10.42.0.12"]);
    assert!(view.error.is_none());
    let reply = monitor
        .execute(&mut client, &view, Command::Join(ID.into()), &mut |_| true)
        .unwrap();
    assert!(reply.error.is_some());
    assert!(client.joined.is_empty());

    client.status = Some(br#"{"info":{"address":"8056c2e21c","online":true}}"#);
    let unavailable = monitor.read(&mut client);
    assert_eq!(unavailable.health, Health::Unknown);
    assert!(unavailable.networks.is_empty());
    assert!(unavailable.device_id.is_none());
    client.info = Fixture::default().info;
    assert!(!monitor.read(&mut client).read_only);
}

#[test]
fn status_socket_reads_one_bounded_response_without_a_request() {
    use std::{io::Write, os::unix::net::UnixStream};
    for size in [42, 1_048_577] {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        let server = std::thread::spawn(move || writer.write_all(&vec![1; size]).unwrap());
        let response = local::read_status(reader);
        server.join().unwrap();
        assert_eq!(
            response.map(|bytes| bytes.len()),
            (size == 42).then_some(size)
        );
    }
}

#[test]
fn failed_network_query_replaces_partial_readings_together() {
    let mut client = Fixture {
        networks: None,
        status: Some(br#"{"info":{"address":"0000000001","online":false},"networks":[]}"#),
        ..Fixture::default()
    };
    let mut monitor = Monitor::default();
    let view = monitor.read(&mut client);
    assert_eq!(view.device_id.as_deref(), Some("0000000001"));
    assert_eq!(view.health, Health::Offline);
    assert!(view.read_only);
    client.status = None;
    let partial = monitor.read(&mut client);
    assert_eq!(partial.health, Health::Online);
    assert!(partial.error.is_some());
}

#[test]
fn both_status_sources_refresh_only_connected_member_directories() {
    let mut client = Fixture {
        directory: Some(
            br#"{"networkId":"8056c2e21c000001","updatedAt":100,
            "members":[{"deviceId":"8056c2e21c","authorized":true,"addresses":[]}]}"#,
        ),
        ..Fixture::default()
    };
    let mut monitor = Monitor::default();
    let view = monitor.read(&mut client);
    assert_eq!(view.networks[0].devices, Some(vec![]));
    assert_eq!(view.networks[0].members_updated_at, Some(100));
    client.info = None;
    client.status = Some(
        br#"{"info":{"address":"8056c2e21c","online":true},
        "networks":[{"nwid":"8056C2E21C000001","status":"OK"}]}"#,
    );
    assert_eq!(monitor.read(&mut client).networks[0].devices, Some(vec![]));
    client.info = Some(br#"{"address":"8056c2e21c","online":false}"#);
    assert!(monitor.read(&mut client).networks[0].devices.is_none());
    client.info = Fixture::default().info;
    client.directory = None;
    let refreshed = monitor.read(&mut client);
    assert!(refreshed.networks[0].devices.is_none());
    assert!(refreshed.networks[0].members_updated_at.is_none());
}
