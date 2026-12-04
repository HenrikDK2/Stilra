use shared_dbus::testing::{ScriptedPeer, TestBus};
use shared_dbus::{Interface, Kind, Message, ObjectServer, Type, Value};

const NAME: &str = "org.example.Device";
const PATH: &str = "/device";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";

/// Client and service connections on one private bus, plus the service's objects.
struct Fixture {
    client: ScriptedPeer,
    service: ScriptedPeer,
    objects: ObjectServer,
}

impl Fixture {
    /// Send a call from the client, dispatch it on the service, and return the reply.
    fn exchange(&mut self, interface: &str, member: &str, args: Vec<Value>) -> Message {
        let serial = self
            .client
            .bus
            .send(Message::call(NAME, PATH, interface, member, args))
            .unwrap();

        let call = self.service.receive(|message| message.kind == Kind::Call);

        for response in self.objects.dispatch(&call) {
            self.service.bus.send(response).unwrap();
        }

        self.client
            .receive(|message| message.reply_serial == Some(serial))
    }
}

fn string(text: &str) -> Value {
    Value::String(text.into())
}

#[test]
fn private_bus() {
    let Some(bus) = TestBus::start() else { return };
    let mut fixture = connect_peers(&bus);

    echo_round_trips_every_type(&mut fixture);
    properties_get_set_and_signal(&mut fixture);
    introspection_lists_members(&mut fixture);
    large_request_flushes_fully(&mut fixture.client);
    measure_round_trip(&mut fixture.client);
}

/// Claim the service name, subscribe the client to property signals, and
/// export one object with a writable property and an echo method.
fn connect_peers(bus: &TestBus) -> Fixture {
    let mut service = bus.peer();
    let mut client = bus.peer();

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

    Fixture {
        client,
        service,
        objects,
    }
}

fn echo_round_trips_every_type(fixture: &mut Fixture) {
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

    let echo = fixture.exchange(NAME, "Echo", vec![payload.clone()]);
    assert_eq!(echo.body, [payload]);
}

fn properties_get_set_and_signal(fixture: &mut Fixture) {
    let enabled = Value::Variant(Box::new(Value::Bool(true)));

    let set_args = vec![string(NAME), string("Enabled"), enabled.clone()];
    let set = fixture.exchange(PROPERTIES, "Set", set_args);
    assert_eq!(set.kind, Kind::Return);

    let get = fixture.exchange(PROPERTIES, "Get", vec![string(NAME), string("Enabled")]);
    assert_eq!(get.body, [enabled]);

    let all = fixture.exchange(PROPERTIES, "GetAll", vec![string(NAME)]);
    assert_eq!(
        all.body[0].as_dict_sv().unwrap()["Enabled"],
        &Value::Bool(true)
    );

    let missing = fixture.exchange(PROPERTIES, "Get", vec![string(NAME), string("Missing")]);
    assert_eq!(
        missing.error_name.as_deref(),
        Some("org.freedesktop.DBus.Error.UnknownProperty")
    );

    let changed = fixture
        .client
        .receive(|message| message.member.as_deref() == Some("PropertiesChanged"));
    assert_eq!(
        changed.body[1].as_dict_sv().unwrap()["Enabled"],
        &Value::Bool(true)
    );
}

fn introspection_lists_members(fixture: &mut Fixture) {
    let info = fixture.exchange(INTROSPECTABLE, "Introspect", vec![]);

    let [Value::String(xml)] = &info.body[..] else {
        panic!("unexpected Introspect reply {:?}", info.body);
    };

    assert!(xml.contains("<method name=\"Echo\">"));
    assert!(xml.contains("<property name=\"Enabled\""));
}

// Exceed the normal socket send buffer. The readiness driver must flush
// the whole request before the daemon can reject its argument signature.
fn large_request_flushes_fully(client: &mut ScriptedPeer) {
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
}

/// Opt-in latency report, enabled by `DBUS_MEASURE_RTT`.
fn measure_round_trip(client: &mut ScriptedPeer) {
    const CALLS: u32 = 100;

    if std::env::var_os("DBUS_MEASURE_RTT").is_none() {
        return;
    }

    let start = std::time::Instant::now();

    for _ in 0..CALLS {
        let serial = client.bus.send(Message::bus("GetId", vec![])).unwrap();
        let reply = client.reply(serial);
        assert!(matches!(&reply.body[..], [Value::String(id)] if id.len() == 32));
    }

    let mean_micros = start.elapsed().as_secs_f64() * 1_000_000.0 / f64::from(CALLS);
    eprintln!(
        "GetId mean {mean_micros:.1} µs ({CALLS} sequential calls, readiness helper included)"
    );
}
