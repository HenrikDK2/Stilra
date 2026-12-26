use super::*;

struct Desk {
    monitors: Vec<MonitorStatus>,
    changes: Vec<(u32, NamedOutput)>,
    primary: Vec<String>,
    path: Option<PathBuf>,
}

impl Monitors for Desk {
    fn monitors(&self) -> Vec<MonitorStatus> {
        self.monitors.clone()
    }

    fn change_monitor(&mut self, id: u32, change: NamedOutput) -> Result<(), String> {
        if change.enabled == Some(false) {
            let monitor = self.monitors.iter_mut().find(|monitor| monitor.id == id);
            monitor.unwrap().shown = None;
        }

        self.changes.push((id, change));
        Ok(())
    }

    fn primary_blocks(&self) -> Vec<String> {
        self.primary.clone()
    }

    fn settings_path(&self) -> Option<PathBuf> {
        self.path.clone()
    }
}

fn desk() -> Desk {
    let shown = Shown {
        size: (2560, 1440),
        refresh_mhz: 143_912,
        scale: "1.25".into(),
        position: (0, 0),
        number: 1,
        workspace: 3,
        primary: true,
    };
    let monitor = |id, name: &str, description: &str, shown| MonitorStatus {
        id,
        name: name.into(),
        description: description.into(),
        shown,
        block: name.into(),
    };

    Desk {
        monitors: vec![
            monitor(1, "DP-1", "ACM Wide 42", Some(shown.clone())),
            monitor(
                2,
                "Virtual-1",
                "",
                Some(Shown {
                    refresh_mhz: 60_000,
                    primary: false,
                    ..shown
                }),
            ),
            monitor(3, "DP-3", "ACM Wide 43", None),
        ],
        changes: Vec::new(),
        primary: vec!["DP-1".into()],
        path: None,
    }
}

fn run(desk: &mut Desk, words: &str) -> Result<String, String> {
    parse(words)
        .and_then(|command| handle(desk, &command))
        .map_err(|refusal| refusal.0)
}

#[test]
fn status_lists_every_monitor() {
    let all = run(&mut desk(), "").unwrap();
    assert_eq!(all, run(&mut desk(), "status").unwrap());
    assert_eq!(
        all.lines().collect::<Vec<_>>(),
        [
            "DP-1: \"ACM Wide 42\" number=1 workspace=3 mode=2560x1440@143.912 scale=1.25 position=0,0 primary",
            "Virtual-1: number=1 workspace=3 mode=2560x1440@60 scale=1.25 position=0,0",
            "DP-3: \"ACM Wide 43\" off",
        ]
    );
    let one = run(&mut desk(), "status \"ACM Wide 43\"").unwrap();
    assert_eq!(one, "DP-3: \"ACM Wide 43\" off");
}

#[test]
fn changes_name_the_monitor_either_way() {
    let mut desk = desk();
    run(&mut desk, "scale 1.5 ACM Wide 43").unwrap();
    run(&mut desk, "position -10,20 Virtual-1").unwrap();
    run(&mut desk, "mode 1920x1080@59.94 DP-1").unwrap();
    run(&mut desk, "primary DP-3").unwrap();
    let ids: Vec<_> = desk.changes.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, [3, 2, 1, 3]);
    let [scale, position, mode, primary] = desk.changes.as_slice() else {
        panic!("four changes");
    };
    assert_eq!(scale.1.scale_120, Some(180));
    assert_eq!(position.1.position, Some((-10, 20)));
    assert_eq!(mode.1.mode.unwrap().refresh_mhz, Some(59_940));
    assert!(primary.1.primary && primary.1.transform.is_none());
}

#[test]
fn wrong_requests_change_nothing() {
    let mut desk = desk();
    for words in [
        "blink DP-1",
        "off",
        "scale 1.5",
        "scale",
        "status --persist",
        "scale 9 DP-1",
        "mode big DP-1",
        "off DP-9",
        "scale 1.5 DP-1 DP-3",
    ] {
        assert!(run(&mut desk, words).is_err(), "{words}");
    }
    assert!(desk.changes.is_empty());

    run(&mut desk, "off Virtual-1").unwrap();
    let error = run(&mut desk, "off DP-1").unwrap_err();
    assert_eq!(error, "DP-1 is the only monitor that is on");
}

#[test]
fn persist_writes_the_block_that_decides_and_keeps_one_primary() {
    let path = std::env::temp_dir().join(format!("stilra-output-{}", std::process::id()));
    std::fs::write(&path, "output DP-1 {\n    primary = yes # desk\n}\n").unwrap();
    let mut desk = desk();
    desk.path = Some(path.clone());
    desk.monitors[2].block = "ACM Wide 43".into();
    run(&mut desk, "primary DP-3 --persist").unwrap();
    run(&mut desk, "scale 2 DP-1 --persist").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        text,
        "output DP-1 {\n    primary = no # desk\n    scale = 2\n}\noutput \"ACM Wide 43\" {\n    primary = yes\n}\n"
    );
}

#[test]
fn persistence_failure_reports_live_change() {
    for path in [None, Some(PathBuf::from("/dev/null/settings"))] {
        let mut desk = desk();
        desk.path = path;
        let error = run(&mut desk, "scale 1.5 DP-1 --persist").unwrap_err();
        assert!(
            error.contains("DP-1") && error.contains("applied live") && error.contains("not saved"),
            "{error}"
        );
        assert_eq!(desk.changes[0].1.scale_120, Some(180));
    }
}
