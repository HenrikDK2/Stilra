use crate::{
    App, Hit, Key, Request, Size, metrics::stat_identity, paint, popup::*, tests::fixture,
};
use std::{
    fs,
    os::fd::AsFd,
    process::Command,
    time::{Duration, Instant},
};
use stilra_app::{
    keymap as key,
    ui::{Scale, Shapes, Text, Theme, Widgets, widgets::ScrollWindow},
    wl::{KeyEvent, PointerEvent, seat::ScrollSource},
};
use stilra_test::KillOnDrop;

fn child(name: &str) -> (KillOnDrop, Key) {
    // A shell that stops itself keeps the long name in argv without relying on
    // argv[0], which multicall coreutils builds reject.
    let child = KillOnDrop::spawn(Command::new("sh").args(["-c", "kill -STOP $$", name])).unwrap();
    let path = format!("/proc/{}/stat", child.id());
    let deadline = Instant::now() + Duration::from_secs(10);

    // Linux lets the parent go on before it publishes the new argv, so an early read finds
    // none. The shell can only stop itself after that.
    loop {
        let stat = fs::read_to_string(&path).unwrap();
        let (key, _, state) = stat_identity(&stat).unwrap();
        if state == 'T' {
            return (child, key);
        }
        assert!(Instant::now() < deadline, "the shell never stopped");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn ticket(app: &App) -> command::Ticket {
    app.dialog
        .as_ref()
        .unwrap()
        .pending_command
        .clone()
        .unwrap()
}

fn press(app: &mut App, sym: u32) {
    app.key_event(KeyEvent {
        key: 0,
        sym,
        text: None,
        mods: if sym == 99 { key::CTRL } else { key::NONE },
        repeated: false,
    });
}

#[test]
fn command_line_includes_the_last_long_argument() {
    let name = format!("{} private-value", "x".repeat(90_000));
    let (_child, key) = child(&name);
    let mut app = fixture();
    app.snapshot.processes[0].key = key;
    app.select(0, key::NONE);
    app.popup_action(Hit::Details);
    let replies = stilra_app::Completions::new(1).unwrap();
    let mut reader = command::Reader::new(&replies, "Inter", "Noto Sans Mono").unwrap();
    assert!(!reader.request(&mut app));
    assert!(!reader.request(&mut app));
    stilra_test::wait_readable(replies.as_fd());
    replies
        .drain(|reply| assert!(reader.receive(&mut app, reply)))
        .unwrap();
    let dialog = app.dialog.as_ref().unwrap();
    assert!(
        dialog
            .lines
            .iter()
            .any(|(label, value)| label == "Command line"
                && value == &format!("sh -c \"kill -STOP $$\" \"{name}\""))
    );
    press(&mut app, 99);
    assert!(app.request.is_none());
    press(&mut app, key::ESC);
    press(&mut app, 99);
    assert!(
        matches!(app.request,Some(Request::Copy(ref tsv)) if !tsv.contains("private-value") && !tsv.contains("Command line"))
    );
}

#[test]
fn stale_and_exited_pids_and_late_replies_cannot_replace_the_active_page() {
    let (child, key) = child("only-this-page");
    let mut app = fixture();
    app.snapshot.processes[0].key = key;
    app.snapshot.processes[1].key = Key {
        start_ticks: key.start_ticks + 1,
        ..key
    };
    app.select(0, key::NONE);
    app.select(1, key::SHIFT);
    app.popup_action(Hit::Details);
    let first = ticket(&app);
    press(&mut app, key::TAB);
    assert_eq!(app.focus, Hit::Confirm);
    press(&mut app, key::RIGHT);
    assert!(!command::Reply::load(first.clone(), "Inter", "Noto Sans Mono").apply(&mut app));
    assert!(command::Reply::load(ticket(&app), "Inter", "Noto Sans Mono").apply(&mut app));
    assert_eq!(
        app.dialog.as_ref().unwrap().lines.last().unwrap().1,
        "Process exited"
    );
    press(&mut app, key::LEFT);
    assert_eq!(app.focus, Hit::Confirm);
    assert!(!command::Reply::load(first, "Inter", "Noto Sans Mono").apply(&mut app));
    drop(child);
    assert!(command::Reply::load(ticket(&app), "Inter", "Noto Sans Mono").apply(&mut app));
    assert_eq!(
        app.dialog.as_ref().unwrap().lines.last().unwrap().1,
        "Process exited"
    );
    press(&mut app, key::ENTER);
    let late = ticket(&app);
    press(&mut app, key::ESC);
    assert!(!command::Reply::unavailable(late).apply(&mut app));
    assert_eq!(app.focus, Hit::Row(1));
    assert_eq!(app.count(), 2);
}

fn scroll(app: &App) -> &ScrollWindow {
    &app.dialog.as_ref().unwrap().list.as_ref().unwrap().scroll
}

fn render(app: &mut App, text: &mut Text, scale: Scale) {
    let mut shapes = Shapes::default();
    let theme = Theme::default();
    let mut widgets = Widgets::new(text, &theme, &mut shapes);
    let area = app.layout.bounds;
    let size = area.scaled(scale);
    let mut pixels = vec![0; (size.width * size.height) as usize];
    let dialog = app.dialog.as_mut().unwrap();
    widgets.draw(&mut pixels, area, scale, |brush| {
        dialog.layout_details(brush, area, false);
        dialog
            .list
            .as_ref()
            .unwrap()
            .paint(brush, dialog.body, &dialog.lines);
    });
    let d = app.dialog.as_ref().unwrap();
    assert_eq!(d.bounds.intersection(area), d.bounds);
    assert_eq!(d.body.y - d.bounds.y - d.header, 8);
    assert_eq!(d.bounds.bottom() - d.footer - d.body.bottom(), 8);
    assert_eq!(d.body.height % d.list.as_ref().unwrap().pitch(), 0);
    assert!(d.body.bottom() < d.cancel.y);
    let (x, y) = d.cancel.center();
    assert_eq!(app.hit(x, y), Hit::Cancel);
}

#[test]
fn command_scroll_reaches_both_edges_after_wrap_resize_and_page_changes() {
    let (_child, key) = child(&"WideWord".repeat(512));
    let mut text = Text::hermetic();
    let small = Size::new(480, 380);
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let mut app = fixture();
        app.resize(small);
        app.snapshot.processes[0].key = key;
        app.select(0, key::NONE);
        app.select(1, key::SHIFT);
        app.popup_action(Hit::Details);
        render(&mut app, &mut text, scale);
        assert!(command::Reply::load(ticket(&app), "Inter", "Noto Sans Mono").apply(&mut app));
        render(&mut app, &mut text, scale);
        assert_eq!(scroll(&app).first(), 0);
        let initial = app.scroll.offset();
        let pointer = app.dialog.as_ref().unwrap().body.center();
        app.pointer = Some(pointer);
        app.pointer_event(
            PointerEvent::Scroll {
                vertical: 10.,
                horizontal: 0.,
                source: ScrollSource::Wheel,
                notches: (0., 1.),
                stop: (false, false),
                mods: Default::default(),
                time: 1,
            },
            &mut text,
        );
        assert!(scroll(&app).first() > 0);
        press(&mut app, key::HOME);
        press(&mut app, key::DOWN);
        assert_eq!(scroll(&app).first(), 1);
        press(&mut app, key::UP);
        assert_eq!(scroll(&app).first(), 0);
        press(&mut app, key::PAGE_DOWN);
        assert!(scroll(&app).first() > 1);
        press(&mut app, key::PAGE_UP);
        assert_eq!(scroll(&app).first(), 0);
        press(&mut app, key::END);
        for size in [Size::new(720, 520), small] {
            app.resize(size);
            render(&mut app, &mut text, scale);
            assert_eq!(scroll(&app).offset(), scroll(&app).max());
        }
        assert_eq!(app.scroll.offset(), initial);
        assert_eq!(app.focus, Hit::Cancel);
        press(&mut app, key::RIGHT);
        assert_eq!(app.dialog.as_ref().unwrap().page, 1);
        assert_eq!(scroll(&app).offset(), 0);
        press(&mut app, key::ESC);
        assert_eq!(app.focus, Hit::Row(1));
    }
}

#[test]
fn property_copy_uses_the_full_display_value_and_never_the_wrapped_command() {
    let mut text = Text::hermetic();
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let mut app = fixture();
        app.select(0, key::NONE);
        app.popup_action(Hit::Details);
        let name = "Long 名 · ".repeat(30);
        let dialog = app.dialog.as_mut().unwrap();
        dialog.lines[1].1.clone_from(&name);
        dialog.lines[5].1 = paint::UNAVAILABLE.into();
        let command = dialog.lines.len() - 1;
        dialog.lines[command].1 = "private argument".into();
        render(&mut app, &mut text, scale);
        let dialog = app.dialog.as_ref().unwrap();
        assert_eq!(dialog.targets.len(), command);
        let (x, y) = dialog.targets[1].center();
        assert_eq!(app.hit(x, y), Hit::Property(1));
        app.popup_action(Hit::Property(5));
        assert!(app.request.is_none());
        app.popup_action(Hit::Property(command));
        assert!(app.request.is_none());
        press(&mut app, key::TAB);
        press(&mut app, key::TAB);
        assert_eq!(app.focus, Hit::Property(1));
        assert!(app.request.is_none());
        press(&mut app, 99);
        assert!(
            matches!(app.request.take(), Some(Request::CopyProperty(1,value)) if value == name)
        );
        let button = |pressed| PointerEvent::Button {
            button: stilra_app::wl::BUTTON_LEFT,
            pressed,
            x: x.into(),
            y: y.into(),
        };
        app.pointer_event(button(true), &mut text);
        assert!(app.request.is_none());
        app.pointer_event(button(false), &mut text);
        assert!(
            matches!(app.request.take(), Some(Request::CopyProperty(1,value)) if value == name)
        );
        assert!(app.dialog.is_some());
        app.dismiss();
        app.popup_action(Hit::End);
        app.popup_action(Hit::Property(0));
        assert!(app.request.is_none());
    }
}
