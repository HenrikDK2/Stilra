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

#[test]
fn only_the_daemon_that_shows_a_question_may_answer_it() {
    let device = Device::Ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)));
    let mut questions = Questions::default();
    questions.sent.insert(3, ("ada".into(), device));

    let from = |sender: &str, mut message: Message| {
        message.sender = Some(sender.into());
        message
    };
    let mut request = Message::call(NAME, PATH, NAME, "Notify", vec![]);
    request.serial = 3;
    request.sender = Some(":1.4".into());
    let shown = from(":1.7", request.reply(vec![Value::U32(5)]));
    assert!(questions.follow(&shown).is_none());

    let invoked = |sender, key: &str| {
        let body = vec![Value::U32(5), Value::String(key.into())];
        from(sender, Message::signal(PATH, NAME, "ActionInvoked", body))
    };
    let closed = |sender| {
        let body = vec![Value::U32(5), Value::U32(2)];
        from(
            sender,
            Message::signal(PATH, NAME, "NotificationClosed", body),
        )
    };
    assert!(questions.follow(&invoked(":1.9", "allow")).is_none());
    assert!(questions.follow(&closed(":1.9")).is_none());
    assert!(
        !questions.is_empty(),
        "another program settled the question"
    );

    let real = invoked(":1.7", "block");
    let ((account, _), key) = questions.follow(&real).unwrap();
    assert_eq!((account.as_str(), key), ("ada", "block"));
    assert!(questions.is_empty());
}
