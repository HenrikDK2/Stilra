mod support;
use shared_dbus::{Interface, Kind, Message, ObjectServer, Type, Value};
use support::{Bus, Peer};

const NAME: &str = "org.example.Device";
const PATH: &str = "/device";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

fn string(text: &str) -> Value {
    Value::String(text.into())
}

fn exchange(
    client: &mut Peer,
    service: &mut Peer,
    objects: &mut ObjectServer,
    interface: &str,
    member: &str,
    args: Vec<Value>,
) -> Message {
    let serial = client
        .bus
        .send(Message::call(NAME, PATH, interface, member, args))
        .unwrap();
    let call = service.receive(|message| message.kind == Kind::Call);
    for response in objects.dispatch(&call) {
        service.bus.send(response).unwrap();
    }
    client.receive(|message| message.reply_serial == Some(serial))
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
fn private_bus() {
    let Some(daemon) = Bus::start() else { return };
    let mut service = Peer::new(&daemon.address);
    let mut client = Peer::new(&daemon.address);
    let serial = service.bus.request_name(NAME, 0).unwrap();
    assert_eq!(service.reply(serial).body, [Value::U32(1)]);
    let serial = client
        .bus
        .add_match("type='signal',interface='org.freedesktop.DBus.Properties'")
        .unwrap();
    client.reply(serial);

    let mut interface = Interface::default();
    interface.property("Enabled", Value::Bool(false), true);
    interface
        .method("Echo", "v", "v", |call| Ok(call.body.clone()))
        .unwrap();
    let mut objects = ObjectServer::default();
    objects.export(PATH, NAME, interface);
    let payload = Value::Variant(Box::new(Value::Struct(vec![
        Value::Byte(255),
        Value::I16(-3),
        Value::U16(4),
        Value::I32(-5),
        Value::U32(6),
        Value::I64(-7),
        Value::U64(8),
        Value::Double(1.25),
        Value::Path(PATH.into()),
        Value::Signature("a{sv}".into()),
        Value::Array(Type::Basic('t'), vec![Value::U64(42)]),
        Value::dict_sv([("Label".into(), string("device"))]),
    ])));
    let echo = exchange(
        &mut client,
        &mut service,
        &mut objects,
        NAME,
        "Echo",
        vec![payload.clone()],
    );
    assert_eq!(echo.body, [payload]);

    let mut property_call = |member, args| {
        exchange(
            &mut client,
            &mut service,
            &mut objects,
            PROPERTIES,
            member,
            args,
        )
    };
    let value = Value::Variant(Box::new(Value::Bool(true)));
    assert_eq!(
        property_call("Set", vec![string(NAME), string("Enabled"), value.clone()]).kind,
        Kind::Return
    );
    assert_eq!(
        property_call("Get", vec![string(NAME), string("Enabled")]).body,
        [value]
    );
    assert_eq!(
        property_call("GetAll", vec![string(NAME)]).body[0]
            .as_dict_sv()
            .unwrap()["Enabled"],
        &Value::Bool(true)
    );
    assert_eq!(
        property_call("Get", vec![string(NAME), string("Missing")])
            .error_name
            .as_deref(),
        Some("org.freedesktop.DBus.Error.UnknownProperty")
    );
    let changed = client.receive(|message| message.member.as_deref() == Some("PropertiesChanged"));
    assert_eq!(
        changed.body[1].as_dict_sv().unwrap()["Enabled"],
        &Value::Bool(true)
    );

    let info = exchange(
        &mut client,
        &mut service,
        &mut objects,
        "org.freedesktop.DBus.Introspectable",
        "Introspect",
        vec![],
    );
    assert!(
        matches!(&info.body[..],[Value::String(xml)] if xml.contains("<method name=\"Echo\">") && xml.contains("<property name=\"Enabled\""))
    );
    // Exceed the normal socket send buffer. The readiness driver must flush
    // the whole request before the daemon can reject its argument signature.
    let large_argument = Value::String("x".repeat(2 * 1024 * 1024));
    let serial = client
        .bus
        .send(Message::bus("GetId", vec![large_argument]))
        .unwrap();
    let error = client.receive(|message| message.reply_serial == Some(serial));
    assert_eq!(
        error.error_name.as_deref(),
        Some("org.freedesktop.DBus.Error.InvalidArgs")
    );

    if std::env::var_os("DBUS_MEASURE_RTT").is_none() {
        return;
    }
    let start = std::time::Instant::now();
    for _ in 0..100 {
        let serial = client.bus.send(Message::bus("GetId", vec![])).unwrap();
        assert!(matches!(&client.reply(serial).body[..],[Value::String(id)] if id.len()==32));
    }
    eprintln!(
        "GetId mean {:.1} µs (100 sequential calls, readiness helper included)",
        start.elapsed().as_secs_f64() * 10_000.0
    );
}
