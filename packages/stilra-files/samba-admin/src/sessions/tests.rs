use super::*;
use stilra_os_files::file_tree::Stage;
use stilra_samba_admin::Availability;

fn share(name: &str, readers: &[&str], writers: &[&str]) -> Export {
    let list = |names: &[&str]| names.iter().map(|s| s.to_string()).collect();
    Export {
        owner: "alex".into(),
        name: name.into(),
        path: "/home/alex/Photos".into(),
        readers: list(readers),
        writers: list(writers),
        available: Availability::All,
    }
}

#[test]
fn whatever_takes_access_away_closes_the_share_and_additions_do_not() {
    let (anna, bob) = ("anna-k7f3", "bob-x2q9");
    let before = [share("Photos", &[anna], &[bob])];
    let closes = |after: &[Export]| !narrowed(&before, after).is_empty();
    assert_eq!(narrowed(&before, &[]), ["Photos"]);
    assert!(closes(&[share("Pictures", &[anna], &[bob])]), "renamed");
    assert!(closes(&[share("Photos", &[], &[bob])]), "person removed");
    assert!(
        closes(&[share("Photos", &[anna, bob], &[])]),
        "may only view"
    );
    let mut nearer = share("Photos", &[anna], &[bob]);
    nearer.available = Availability::Private;
    assert!(closes(&[nearer]), "fewer networks");
    assert!(!closes(&before));
    assert!(!closes(&[share("Photos", &["carl-2222"], &[bob, anna])]));
}

#[derive(Default)]
struct Fake {
    log: Vec<String>,
    stopped: bool,
    failing: &'static [&'static str],
}

impl Fake {
    fn step(&mut self, what: &str) -> Result<(), Error> {
        self.log.push(what.into());
        let failed = self.failing.iter().any(|f| what.starts_with(f));
        if failed { Err(Error::Failed) } else { Ok(()) }
    }
}

impl Samba for Fake {
    fn running(&mut self) -> bool {
        !self.stopped
    }
    fn reload(&mut self) -> Result<(), Error> {
        self.step("reload")
    }
    fn close(&mut self, share: &str) -> Result<(), Error> {
        self.step(&format!("close {share}"))
    }
    fn restart(&mut self) -> Result<(), Error> {
        self.step("restart")
    }
    fn stop(&mut self) -> Result<(), Error> {
        self.step("stop")
    }
}

#[test]
fn connections_end_even_when_samba_does_not_answer() {
    let both = ["A".to_owned(), "B".to_owned()];
    let run = |failing| {
        let mut fake = Fake {
            failing,
            ..Fake::default()
        };
        (end_with(&both, &mut fake), fake.log)
    };
    let all = ["reload", "close A", "close B"];
    assert_eq!(run(&[]), (Ok(()), all.map(str::to_owned).to_vec()));
    for broken in [&["reload"], &["close A"], &["close B"]] as [&[&str]; 3] {
        let (result, log) = run(broken);
        assert_eq!(result, Ok(()));
        assert_eq!(log[..3], all, "{broken:?}");
        assert_eq!(log[3..], ["restart"], "{broken:?}");
    }
    let (result, log) = run(&["reload", "restart"]);
    assert_eq!((result, log.last().unwrap().as_str()), (Ok(()), "stop"));
    assert_eq!(run(&["reload", "restart", "stop"]).0, Err(Error::Failed));
}

#[test]
fn announced_shares_are_closed_by_whichever_helper_comes_next() {
    let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-closing-").unwrap();
    let path = stage.path().join("closing");
    let mut fake = Fake::default();
    assert_eq!(end_in(&path, &mut fake), Ok(()));
    assert!(fake.log.is_empty(), "nothing announced");
    announce_in(&path, &["My photos".into()]).unwrap();
    announce_in(&path, &["B".into()]).unwrap();
    let mut deaf = Fake {
        failing: &["reload", "restart", "stop"],
        ..Fake::default()
    };
    assert_eq!(end_in(&path, &mut deaf), Err(Error::Failed));
    assert_eq!(end_in(&path, &mut fake), Ok(()));
    assert_eq!(fake.log, ["reload", "close My photos", "close B"]);
    assert!(!path.exists());
    // A damaged list can't say what to close, so every connection ends.
    fs::write(&path, "--help\n").unwrap();
    let mut fake = Fake::default();
    assert_eq!(end_in(&path, &mut fake), Ok(()));
    assert_eq!(fake.log, ["reload", "restart"]);
}

#[test]
fn nothing_is_asked_of_a_stopped_samba() {
    let mut fake = Fake {
        stopped: true,
        failing: &["reload", "close", "restart", "stop"],
        ..Fake::default()
    };
    assert_eq!(end_with(&["A".into()], &mut fake), Ok(()));
    assert!(fake.log.is_empty());
}
