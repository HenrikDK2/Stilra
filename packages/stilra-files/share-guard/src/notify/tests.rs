use super::*;
use std::net::{IpAddr, Ipv4Addr};
use stilra_dbus::{own_name, testing::TestBus};

fn title(message: &Message) -> &str {
    match &message.body[3] {
        Value::String(title) => title,
        other => panic!("unexpected title {other:?}"),
    }
}

#[test]
fn a_notice_left_while_a_question_is_open_is_shown_at_once() {
    let Some(daemon) = TestBus::start() else {
        return;
    };
    let mut desktop = daemon.peer();
    let _name = own_name(&mut desktop.bus, NAME, 0).unwrap();
    let directory = daemon.sandbox().join("notices");
    fs::create_dir(&directory).unwrap();
    let device = Device::Ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)));
    let question = Notice::new_device("Ada", "ada", device, "Laptop", "192.0.2.7");
    fs::write(directory.join("1.json"), question.encode()).unwrap();
    let bus = Connection::connect(daemon.address()).unwrap();
    let shown = directory.clone();
    let notifier = std::thread::spawn(move || serve(bus, &shown));

    let notify = |m: &Message| m.member.as_deref() == Some("Notify");
    let asked = desktop.receive(notify);
    assert_eq!(title(&asked), question.title);
    desktop.bus.send(asked.reply(vec![Value::U32(5)])).unwrap();

    // Left before the question is closed, so the notifier has to see it first.
    let lockout = Notice::lockout("Ada", "Music");
    let (staged, left) = (directory.join("2.part"), directory.join("2.json"));
    fs::write(&staged, lockout.encode()).unwrap();
    fs::rename(&staged, &left).unwrap();
    desktop
        .bus
        .send(Message::signal(
            PATH,
            NAME,
            "NotificationClosed",
            vec![Value::U32(5), Value::U32(2)],
        ))
        .unwrap();

    notifier.join().unwrap().unwrap();
    assert!(!left.exists(), "the later notice still waits");
    assert_eq!(title(&desktop.receive(notify)), lockout.title);
}

/// The notification body is markup and the title is not, so escapes would show in it.
#[test]
fn only_the_body_is_escaped() {
    let name = "Ann & <b>Bob</b>\n";
    let device = Device::Ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)));
    let message = call(&Notice::new_device(name, "ann", device, name, "192.0.2.7"));

    assert_eq!(
        title(&message),
        "Ann & <b>Bob</b> is trying to sign in from a new device"
    );
    assert!(
        matches!(&message.body[4], Value::String(body)
            if body == "Ann &amp; &lt;b&gt;Bob&lt;/b&gt; · 192.0.2.7"),
        "{:?}",
        message.body[4]
    );
}
