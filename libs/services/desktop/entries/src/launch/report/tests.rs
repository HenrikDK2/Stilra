use stilra_dbus::{Value, testing::TestBus};

use super::*;

#[test]
fn a_failure_notice_arrives_through_a_real_bus_before_the_call_returns() {
    let Some(daemon) = TestBus::start() else {
        return;
    };

    let mut server = daemon.peer();
    let name = vec![
        Value::String("org.freedesktop.Notifications".into()),
        Value::U32(0),
    ];
    let serial = server.bus.send(Message::bus("RequestName", name)).unwrap();
    server.reply(serial);

    // Repeated: a notice dropped with its connection was lost every time.
    for _ in 0..5 {
        let address = daemon.address().to_owned();
        let sender = std::thread::spawn(move || {
            let notice = error_notice("Stilra", "", "Cannot open Editor", "gone <&>");
            deliver(Connection::connect(&address).unwrap(), notice)
        });
        let call = server.receive(|message| message.member.as_deref() == Some("Notify"));
        assert!(matches!(&call.body[3], Value::String(summary) if summary == "Cannot open Editor"));
        server.bus.send(call.reply(Vec::new())).unwrap();
        server.bus.flush().unwrap();
        sender.join().unwrap().unwrap();
    }
}
