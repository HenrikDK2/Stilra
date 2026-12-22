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
fn a_level_survives_a_restart_without_process_details() {
    let dir = Sandbox::new("panel-sound");
    let path = dir.join("stilra/panel-sound");
    let mut memory = Memory::at(Some(path.clone()));
    assert!(memory.learn(&app("Firefox"), &[100, 200], true, true));
    memory.save();

    let again = Memory::at(Some(path.clone()));
    let known = &again.apps[0];
    assert_eq!(
        (known.volume.as_slice(), known.muted),
        (&[100, 200][..], true)
    );
    assert_eq!(known.app.name.as_deref(), Some("Firefox"));
    assert_eq!((known.app.pid, known.app.client), (None, None));

    // Nothing changed, so nothing is written.
    std::fs::remove_file(&path).unwrap();
    assert!(!memory.learn(&app("Firefox"), &[100, 200], true, false));
    memory.save();
    assert!(!path.exists());
}

#[test]
fn the_least_recently_played_app_leaves_first() {
    let mut memory = Memory::at(None);
    for number in 0..MAX_APPS {
        memory.learn(&app(&format!("App{number}")), &[1], false, true);
    }
    // The oldest plays again, at the same level.
    memory.learn(&app("App0"), &[1], false, true);
    memory.learn(&app("New"), &[1], false, true);

    let names: Vec<_> = memory
        .apps
        .iter()
        .filter_map(|known| known.app.name.as_deref())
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
    memory.learn(&electron("discord"), &[10], false, true);
    assert!(!memory.shared(&electron("discord")));
    memory.learn(&electron("slack"), &[20], false, true);
    assert!(memory.shared(&electron("discord")) && memory.shared(&electron("slack")));
    assert!(!memory.shared(&app("Firefox")));
}

#[test]
fn a_damaged_or_huge_file_gives_what_is_readable() {
    let dir = Sandbox::new("panel-sound-damaged");
    let path = dir.join("panel-sound");
    let good = "sink-input-by-application-name:Music\tMusic\t\tmusic\t\t\t500\n";
    let lines = [
        "",
        "\tno entry\t\t\t\t\t500",
        "entry\tname\tid\tbinary\ticon\t\tloud",
        "entry\tname\tid\tbinary\ticon\t\t1 2 3 4 5 6 7 8 9",
        "entry\tname\tid\tbinary\ticon\t\t5\textra",
        "entry\tname",
    ];
    std::fs::write(&path, format!("{}\n{good}", lines.join("\n"))).unwrap();
    let memory = Memory::at(Some(path.clone()));
    assert_eq!(memory.apps.len(), 1);
    assert_eq!(memory.apps[0].volume, [500]);

    std::fs::write(&path, good.repeat(100_000)).unwrap();
    assert!(Memory::at(Some(path.clone())).apps.len() <= MAX_APPS);
    std::fs::write(&path, [0xff; 64]).unwrap();
    assert!(Memory::at(Some(path)).apps.is_empty());
}
