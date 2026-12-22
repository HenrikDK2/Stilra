//! The compositor switches Vulkan layers off for itself. Programs it starts keep what the
//! user set, or games lose their overlays, frame limiters and GPU offload.
use std::{path::Path, process::Command, time::Duration};
use stilra_test::{KillOnDrop, Sandbox};

const LAYERS: &str = "VK_LOADER_LAYERS_DISABLE";

/// Lines of the environments an autostarted program and the portal got.
fn environments(label: &str, layers: Option<&str>) -> [Vec<String>; 2] {
    let sandbox = Sandbox::new(label);
    let write = |name: &str| {
        let path = sandbox.join(name);
        let script = sandbox.join(format!("{name}.sh"));
        let text = format!("env > '{0}.part'\nmv '{0}.part' '{0}'\n", path.display());
        std::fs::write(&script, text).unwrap();
        (path, format!("sh {}", script.display()))
    };
    let (started, start) = write("started");
    let (portal, portal_command) = write("portal");
    let config = sandbox.join("wm.conf");
    std::fs::write(&config, format!("app probe {{\n start = {start}\n}}\n")).unwrap();

    let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-wm"));
    sandbox.apply_xdg(&mut command);
    command
        .args(["--backend", "headless", "--socket", "wm-test"])
        .args(["--size", "320x240", "--config"])
        .arg(config)
        .env("WM_TEST_COMPANIONS", "off")
        .env("WM_TEST_IDLE", "off")
        .env("WM_PORTAL", portal_command)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .env_remove(LAYERS);
    if let Some(value) = layers {
        command.env(LAYERS, value);
    }
    let (_process, line) = KillOnDrop::spawn_ready(&mut command).unwrap();
    assert_eq!(line, "wm-test");

    [started, portal].map(|path| lines(&path))
}

fn lines(path: &Path) -> Vec<String> {
    for _ in 0..1000 {
        if let Ok(text) = std::fs::read_to_string(path) {
            return text.lines().map(str::to_owned).collect();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{} was not started", path.display());
}

fn assert_layers(label: &str, set: Option<&str>) {
    let expected: Vec<String> = set
        .iter()
        .map(|value| format!("{LAYERS}={value}"))
        .collect();

    for environment in environments(label, set) {
        assert!(environment.iter().any(|line| line.starts_with("PATH=")));
        let about: Vec<_> = environment
            .into_iter()
            .filter(|line| line.contains("LAYERS_DISABLE"))
            .collect();
        assert_eq!(about, expected);
    }
}

#[test]
fn programs_do_not_inherit_the_layer_switch_off() {
    assert_layers("child-env-unset", None);
}

#[test]
fn programs_keep_the_layers_the_user_disabled() {
    assert_layers("child-env-set", Some("~implicit~"));
    assert_layers("child-env-all", Some("*"));
}
