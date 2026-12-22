use super::*;
use std::collections::HashMap;

/// Processes by number: parent and program.
pub(in crate::apps) struct Table(pub HashMap<u32, (u32, &'static str)>);

impl Processes for Table {
    fn parent(&self, pid: u32) -> Option<u32> {
        self.0.get(&pid).map(|(parent, _)| *parent)
    }

    fn program(&self, pid: u32) -> Option<String> {
        self.0.get(&pid).map(|(_, program)| (*program).to_owned())
    }
}

fn app(key: &str, names: &[&str], pid: u32) -> Running {
    Running {
        key: key.into(),
        label: key.into(),
        names: names.iter().map(|name| (*name).into()).collect(),
        pids: vec![pid],
        ..Running::default()
    }
}

fn sound(name: &str, binary: &str, pid: u32) -> Identity {
    Identity {
        name: Some(name.into()),
        binary: Some(binary.into()),
        pid: Some(pid),
        ..Identity::default()
    }
}

#[test]
fn streams_find_their_app_by_process_then_by_name() {
    let running = [
        app("discord", &["discord"], 100),
        app("slack", &["slack"], 200),
        app("chromium-browser", &["chromium-browser", "chromium"], 300),
        app(
            "org.mozilla.firefox",
            &["org.mozilla.firefox", "Firefox"],
            0,
        ),
        app("steam_app_620", &["steam_app_620"], 500),
        Running {
            hosts: true,
            ..app("foot", &["foot"], 600)
        },
        app("net.example.Player", &["java", "net.example.Player"], 700),
    ];
    let table = Table(HashMap::from([
        (100, (1, "Discord")),
        (110, (100, "Discord")),
        (111, (110, "Discord")),
        (200, (1, "slack")),
        (210, (200, "slack")),
        (300, (1, "chromium")),
        (500, (400, "wine64-preloader")),
        (610, (600, "bash")),
        (611, (610, "ffplay")),
        (700, (1, "java")),
        // An unrelated process that has the number a sandboxed app reports for itself.
        (2, (100, "kworker")),
    ]));
    let cases = [
        // Every Electron app plays as "Chromium"; the process tells them apart.
        (sound("Chromium", "Discord", 111), Some("discord")),
        (sound("Chromium", "slack", 210), Some("slack")),
        (sound("Chromium", "chromium", 300), Some("chromium-browser")),
        // Outside its process table an Electron app is not the browser.
        (sound("Chromium", "teams", 9), None),
        // Flatpak: the number belongs to the sandbox.
        (sound("Firefox", "firefox", 2), Some("org.mozilla.firefox")),
        // Wine, where the stream names the game and not the window.
        (
            sound("Portal 2", "wine64-preloader", 500),
            Some("steam_app_620"),
        ),
        (
            sound("ALSA plug-in [java]", "java", 700),
            Some("net.example.Player"),
        ),
        // A player started in a terminal is not the terminal.
        (sound("ffplay", "ffplay", 611), None),
        (sound("Unknown", "unknown", 9), None),
        (Identity::default(), None),
    ];

    for (sound, expected) in cases {
        let found = owner(&sound, &running, &table).map(|index| running[index].key.as_str());
        assert_eq!(found, expected, "{sound:?}");
    }
}

#[test]
fn packaging_marks_and_letter_case_do_not_hide_a_program() {
    for name in [".firefox-wrapped", "Firefox", "firefox.exe"] {
        assert_eq!(program(name), "firefox");
    }
    let running = [app("firefox", &["firefox"], 40)];
    let table = Table(HashMap::from([(40, (1, ".firefox-wrapped"))]));
    let sound = sound("Browser", "firefox", 40);
    assert_eq!(owner(&sound, &running, &table), Some(0));
}

#[test]
fn a_process_loop_ends() {
    let table = Table(HashMap::from([(7, (8, "a")), (8, (7, "a"))]));
    assert_eq!(owner(&sound("a", "a", 7), &[], &table), None);
}

#[test]
fn this_process_has_a_parent_and_a_program() {
    let own = std::process::id();
    assert!(Proc.program(own).is_some());
    assert_eq!(Proc.parent(u32::MAX), None);
}
