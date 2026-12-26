use super::*;
use stilra_test::Sandbox;

fn app(name: &str) -> Identity {
    Identity {
        name: Some(name.into()),
        binary: Some(name.to_lowercase()),
        entry: Some(format!("sink-input-by-application-name:{name}")),
        pid: Some(4),
        client: Some(5),
        ..Identity::default()
    }
}

#[test]
fn names_survive_a_restart_without_process_details() {
    let dir = Sandbox::new("panel-sound");
    let path = dir.join("stilra/panel-sound");
    let mut memory = Memory::at(Some(path.clone()));
    assert!(memory.learn(&app("Firefox")));
    memory.save();

    let again = Memory::at(Some(path.clone()));
    let known = &again.apps[0];
    assert_eq!(known.name.as_deref(), Some("Firefox"));
    assert_eq!(known.binary.as_deref(), Some("firefox"));
    assert_eq!((known.pid, known.client), (None, None));

    // Nothing changed, so nothing is written.
    std::fs::remove_file(&path).unwrap();
    assert!(!memory.learn(&app("Firefox")));
    memory.save();
    assert!(!path.exists());
}

#[test]
fn the_least_recently_played_app_leaves_first() {
    let mut memory = Memory::at(None);
    for number in 0..MAX_APPS {
        memory.learn(&app(&format!("App{number}")));
    }
    // The oldest plays again.
    memory.learn(&app("App0"));
    memory.learn(&app("New"));

    let names: Vec<_> = memory
        .apps
        .iter()
        .filter_map(|known| known.name.as_deref())
        .collect();
    assert_eq!(names.len(), MAX_APPS);
    assert!(names.contains(&"App0") && !names.contains(&"App1"));
}

#[test]
fn programs_under_one_name_are_told_apart() {
    let mut memory = Memory::at(None);
    let electron = |binary: &str| Identity {
        binary: Some(binary.into()),
        ..app("Chromium")
    };
    memory.learn(&electron("discord"));
    assert!(!memory.shared(&electron("discord")));
    memory.learn(&electron("slack"));
    assert!(memory.shared(&electron("discord")) && memory.shared(&electron("slack")));
    assert!(!memory.shared(&app("Firefox")));
}

#[test]
fn a_damaged_or_huge_file_gives_what_is_readable() {
    let dir = Sandbox::new("panel-sound-damaged");
    let path = dir.join("panel-sound");
    let good = "sink-input-by-application-name:Music\tMusic\t\tmusic\t\n";
    let lines = [
        "",
        "\tno entry\t\t\t",
        "entry\tname\tid\tbinary\ticon\textra",
        "entry\tname",
    ];
    std::fs::write(&path, format!("{}\n{good}", lines.join("\n"))).unwrap();
    let memory = Memory::at(Some(path.clone()));
    assert_eq!(memory.apps.len(), 1);
    assert_eq!(memory.apps[0].name.as_deref(), Some("Music"));

    std::fs::write(&path, good.repeat(100_000)).unwrap();
    assert!(Memory::at(Some(path.clone())).apps.len() <= MAX_APPS);
    std::fs::write(&path, [0xff; 64]).unwrap();
    assert!(Memory::at(Some(path)).apps.is_empty());
}

#[test]
fn history_byte_budget_keeps_whole_utf8_records() {
    let dir = Sandbox::new("panel-history-budget");
    let path = dir.join("panel-sound");
    let mut memory = Memory::at(Some(path.clone()));
    let text = "é".repeat(128);
    for i in 0..MAX_APPS {
        let identity = Identity {
            entry: Some(format!("sink-input-by-application-name:{i}")),
            id: Some(text.clone()),
            icon: Some(text.clone()),
            name: Some(text.clone()),
            binary: Some(text.clone()),
            ..Default::default()
        };
        memory.learn(&identity);
    }

    memory.save();
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.len() as u64 <= MAX_BYTES);
    assert!(bytes.ends_with(b"\n"));
    let again = read(&path).unwrap();
    assert!(!again.is_empty());
    assert_eq!(again, memory.apps[..again.len()]);
}
