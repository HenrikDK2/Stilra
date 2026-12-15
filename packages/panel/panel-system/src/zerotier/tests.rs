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
    joined: Vec<String>,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            state: "active",
            enabled: "enabled",
            allow: true,
            info: Some(br#"{"address":"8056c2e21c","online":true}"#),
            joined: vec![],
        }
    }
}

impl Client for Fixture {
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
            ("zerotier-cli", ["-j", "listnetworks"]) => Some(NETWORKS.to_vec()),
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
    assert_eq!(online.firewall, None);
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
