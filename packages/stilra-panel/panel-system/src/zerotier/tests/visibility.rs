use super::{
    local::{Client, Monitor},
    *,
};

#[test]
fn visibility_tracks_installation_not_boot_enablement() {
    let mut monitor = Monitor::default();
    for (state, enabled, health) in [
        ("active", "enabled", Health::Unknown),
        ("active", "disabled", Health::Unknown),
        ("inactive", "enabled", Health::Stopped),
        ("inactive", "disabled", Health::Stopped),
        ("inactive", "static", Health::Stopped),
    ] {
        let mut client = Fixture {
            state,
            enabled,
            info: None,
            networks: None,
            ..Fixture::default()
        };
        let view = monitor.read(&mut client);
        assert!(view.visible, "{state} {enabled}");
        assert_eq!(view.health, health, "{state} {enabled}");
    }
}

#[test]
fn not_installed_stays_hidden() {
    struct Missing;
    impl Client for Missing {
        fn status(&mut self) -> Option<Vec<u8>> {
            None
        }
        fn directory(&mut self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn run(&mut self, program: &str, _: &[&str]) -> Option<Vec<u8>> {
            (program == "systemctl")
                .then(|| b"LoadState=not-found\nUnitFileState=\nActiveState=inactive\n".to_vec())
        }
    }
    let mut monitor = Monitor::default();
    assert!(!monitor.read(&mut Missing).visible);
}
