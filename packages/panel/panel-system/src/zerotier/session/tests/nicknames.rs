use super::*;
use std::path::PathBuf;

fn file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("stilra-session-{name}-{}", std::process::id()))
}

#[test]
fn a_nickname_applies_at_once_wins_over_announced_names_and_survives_reload() {
    let path = file("nick");
    let _ = std::fs::remove_file(&path);
    let mut session = Session::new(Box_::default(), Nicknames::at(Some(path.clone())));
    session.start();
    let sink = std::cell::RefCell::new(Vec::new());
    let mut publish = |s: Snapshot| {
        sink.borrow_mut().push(s);
        true
    };
    let now = Moment::now();
    session.command(Command::Probing(true), now, &mut publish);
    session.command(
        Command::Watch(Watch::Members(NWID.into())),
        now,
        &mut publish,
    );
    let name = |s: &Snapshot| s.networks[0].peers.as_ref().unwrap().list[0].name.clone();
    assert_eq!(
        name(&session.current).source,
        Source::Announced(Via::NetBios)
    );

    session.command(
        Command::Nickname("2222222222".into(), Some("Mum".into())),
        now,
        &mut publish,
    );
    assert_eq!(name(&session.current).text, "Mum");
    assert_eq!(name(&session.current).source, Source::Nickname);
    let reply = sink.borrow().last().unwrap().clone();
    assert_eq!(
        reply.reply,
        Some(Command::Nickname("2222222222".into(), Some("Mum".into())))
    );
    assert!(reply.error.is_none());

    // A new session reads the same file.
    assert_eq!(
        Nicknames::at(Some(path.clone())).get("2222222222"),
        Some("Mum")
    );

    session.command(
        Command::Nickname("2222222222".into(), Some("   ".into())),
        now,
        &mut publish,
    );
    assert_eq!(
        name(&session.current).source,
        Source::Announced(Via::NetBios),
        "empty reverts"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_still_invalid_name_keeps_the_previous_nickname_and_reports_once() {
    let path = file("invalid");
    let _ = std::fs::remove_file(&path);
    let mut session = Session::new(Box_::default(), Nicknames::at(Some(path.clone())));
    session.start();
    let sink = std::cell::RefCell::new(Vec::new());
    let mut publish = |s: Snapshot| {
        sink.borrow_mut().push(s);
        true
    };
    let now = Moment::now();
    session.command(
        Command::Nickname("2222222222".into(), Some("Mum".into())),
        now,
        &mut publish,
    );
    assert!(sink.borrow().last().unwrap().name_failure.is_none());
    session.command(
        Command::Nickname("2222222222".into(), Some("bad\nname".into())),
        now,
        &mut publish,
    );
    let reply = sink.borrow().last().unwrap().clone();
    assert!(reply.name_failure.is_some() && reply.error.is_none());
    assert_eq!(
        Nicknames::at(Some(path.clone())).get("2222222222"),
        Some("Mum")
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_unsaveable_nickname_reports_an_error_and_keeps_the_discovered_name() {
    let mut session = Session::new(Box_::default(), Nicknames::at(None));
    session.start();
    let mut sink = Vec::new();
    session.command(
        Command::Nickname("2222222222".into(), Some("Mum".into())),
        Moment::now(),
        &mut |s| {
            sink.push(s);
            true
        },
    );
    assert!(sink[0].name_failure.is_some() && sink[0].error.is_none());
    assert_eq!(
        sink[0].reply,
        Some(Command::Nickname("2222222222".into(), Some("Mum".into())))
    );
}
