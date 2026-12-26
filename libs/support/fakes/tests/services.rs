//! Thread and socket fakes against real clients: UDisks over a private bus, Pulse and greetd
//! over their sockets.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
mod bus;
use stilra_dbus::{Message, Value};
use stilra_fakes::bus::Peer;
use stilra_fakes::greetd::{Greetd, Reply};
use stilra_fakes::pulse::{Pulse, PulseConfig, PulseEvent};
use stilra_fakes::pulse_wire::number;
use stilra_fakes::udisks::{self, Udisks};
use stilra_fakes::value::{properties, string as text};

const READY_LIMIT: Duration = Duration::from_millis(20);

/// The first start within `READY_LIMIT`. A busy machine delays some starts; a fake that waits
/// for something delays them all.
fn ready_in_time<T>(mut start: impl FnMut() -> (Duration, T)) -> T {
    let mut slow = Vec::new();

    while slow.len() < 10 {
        let (took, ready) = start();

        if took < READY_LIMIT {
            return ready;
        }

        slow.push(took);
    }

    panic!("ready after {slow:?}");
}

fn call(peer: &mut Peer, path: &str, interface: &str, member: &str, body: Vec<Value>) -> Message {
    let serial = peer
        .send(Message::call(udisks::NAME, path, interface, member, body))
        .unwrap();

    peer.reply_to(serial).unwrap()
}

#[test]
fn udisks_serves_the_drive_and_holds_the_device_until_released() {
    let directory = stilra_test::Sandbox::new("fakes-udisks");
    let device = directory.join("disk");
    std::fs::write(&device, [7u8; 4096]).unwrap();
    let device = device.to_str().unwrap();
    // A bus for each start: the last fake may still own the name on the old one.
    let Some((fake, bus)) = ready_in_time(|| {
        let Some(bus) = bus::start() else {
            return (Duration::ZERO, None);
        };
        let started = Instant::now();
        let fake = Udisks::start(bus.address(), device, "/mnt/journey", true).unwrap();
        (started.elapsed(), Some((fake, bus)))
    }) else {
        return;
    };

    let mut client = Peer::connect(bus.address()).unwrap();
    let rule = "type='signal',interface='org.freedesktop.DBus.Properties'";
    let serial = client.bus.add_match(rule).unwrap();
    client.reply_to(serial).unwrap();

    let root = "/org/freedesktop/UDisks2";
    let managed = call(
        &mut client,
        root,
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        vec![],
    );
    let Value::Array(_, objects) = &managed.body[0] else {
        panic!("{managed:?}")
    };

    assert_eq!(objects.len(), 2, "drive and block device");
    assert!(!fake.mounted());

    let mount = call(
        &mut client,
        udisks::BLOCK,
        "org.freedesktop.UDisks2.Filesystem",
        "Mount",
        vec![properties([])],
    );
    assert_eq!(mount.body, [text("/mnt/journey")]);
    let changed = client
        .receive(|message| message.member.as_deref() == Some("PropertiesChanged"))
        .unwrap();
    assert_eq!(changed.path.as_deref(), Some(udisks::BLOCK));
    assert!(fake.mounted());

    let open = client
        .send(Message::call(
            udisks::NAME,
            udisks::BLOCK,
            "org.freedesktop.UDisks2.Block",
            "OpenDevice",
            vec![text("r+"), properties([])],
        ))
        .unwrap();
    fake.expect_call("OpenDevice");
    assert!(!client.has_reply_for(open), "held until released");
    fake.release_open();
    let reply = client.reply_to(open).unwrap();
    assert_eq!(reply.body, [Value::Fd(0)]);
    let mut disk = std::fs::File::from(reply.fds[0].try_clone().unwrap());
    let mut first = [0; 4];
    disk.read_exact(&mut first).unwrap();
    assert_eq!(first, [7; 4]);
    drop(fake); // Shut down the service before its private bus.
}

fn command(stream: &mut UnixStream, code: u32, args: &[u8]) -> Vec<u8> {
    let body = [number(code), number(1), args.to_vec()].concat();
    let header = [
        (body.len() as u32).to_be_bytes().as_slice(),
        &u32::MAX.to_be_bytes(),
        &[0; 12],
    ]
    .concat();
    stream.write_all(&[header, body].concat()).unwrap();

    packet(stream)
}

fn packet(stream: &mut UnixStream) -> Vec<u8> {
    let mut header = [0; 20];
    stream.read_exact(&mut header).unwrap();
    let mut payload = vec![0; u32::from_be_bytes(header[..4].try_into().unwrap()) as usize];
    stream.read_exact(&mut payload).unwrap();

    payload
}

#[test]
fn pulse_answers_state_and_reports_what_the_client_changes() {
    let directory = stilra_test::Sandbox::new("fakes-pulse");
    let socket = directory.join("pulse");
    let fake = ready_in_time(|| {
        let started = Instant::now();
        let config = PulseConfig::from_env(true, false, false);
        let fake = Pulse::start(&socket, config, false).unwrap();
        (started.elapsed(), fake)
    });
    let mut client = UnixStream::connect(&socket).unwrap();

    let info = command(&mut client, 20, b"");
    assert!(info.windows(7).any(|window| window == b"Journey"));
    assert!(
        info.windows(4).any(|window| window == b"mic\0"),
        "default source is the microphone"
    );

    let volume = [
        number(1).as_slice(),
        b"N",
        b"v\x02",
        &40000u32.to_be_bytes(),
        &40000u32.to_be_bytes(),
    ]
    .concat();
    command(&mut client, 36, &volume);
    assert_eq!(fake.expect(|_| true), PulseEvent::Volume(40000));
    let sinks = command(&mut client, 22, b"");
    assert!(sinks.windows(8).any(|window| window == b"Speakers"));
    assert_eq!(fake.volume(), 40000);

    command(&mut client, 35, &number(6));
    let mute = [number(10), b"N1".to_vec()].concat();
    command(&mut client, 40, &mute);
    assert_eq!(fake.expect(|_| true), PulseEvent::SourceMuted(true));
    // The mute is followed by a source-changed subscription event.
    assert!(!packet(&mut client).is_empty());

    fake.emit(0x12, 25);
    assert_eq!(
        packet(&mut client),
        stilra_fakes::pulse_wire::event(0x12, 25)
    );
}

#[test]
fn greetd_plays_one_login_conversation() {
    let directory = stilra_test::Sandbox::new("fakes-greetd");
    let socket = directory.join("greetd");
    let fake = Greetd::bind(&socket).unwrap();
    let greeter = std::thread::spawn(move || {
        let mut stream = UnixStream::connect(&socket).unwrap();
        let mut exchange = |request: &str| {
            stream
                .write_all(&(request.len() as u32).to_ne_bytes())
                .unwrap();
            stream.write_all(request.as_bytes()).unwrap();
            let mut size = [0; 4];
            stream.read_exact(&mut size).unwrap();
            let mut reply = vec![0; u32::from_ne_bytes(size) as usize];
            stream.read_exact(&mut reply).unwrap();
            String::from_utf8(reply).unwrap()
        };

        let prompt = exchange(r#"{"type":"create_session","username":"alex"}"#);
        assert!(prompt.contains(r#""auth_message":"Password:""#), "{prompt}");
        assert!(
            exchange(r#"{"type":"post_auth_message_response","response":"test"}"#)
                .contains("success")
        );
        assert!(
            exchange(r#"{"type":"start_session","cmd":["'stilra-session'"],"env":["A=b"]}"#)
                .contains("success")
        );
    });

    let mut conversation = fake.accept().unwrap();
    let start = conversation
        .login_attempt("alex", "test", &Reply::Success)
        .unwrap();
    assert_eq!(start.kind, "start_session");
    assert_eq!(start.cmd, ["'stilra-session'"]);
    assert_eq!(start.env, ["A=b"]);
    greeter.join().unwrap();
}

#[test]
fn pulse_masks_are_per_connection_and_replaceable() {
    let root = stilra_test::Sandbox::new("subscriptions");
    let path = root.join("pulse");
    let fake = Pulse::start(&path, PulseConfig::default(), false).unwrap();
    let mut a = UnixStream::connect(&path).unwrap();
    let mut b = UnixStream::connect(&path).unwrap();
    for stream in [&a, &b] {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
    }

    command(&mut a, 35, &number(1));
    command(&mut b, 35, &number(2));
    fake.emit(0x10, 1);
    fake.emit(0x11, 2);
    assert_eq!(packet(&mut a), stilra_fakes::pulse_wire::event(0x10, 1));
    assert_eq!(packet(&mut b), stilra_fakes::pulse_wire::event(0x11, 2));
    command(&mut a, 35, &number(0));
    assert_eq!(fake.subscription(), 2);

    // The server removes the subscriber before closing its socket. The read
    // timeout bounds the wait for that acknowledgement.
    b.shutdown(std::net::Shutdown::Write).unwrap();
    assert_eq!(b.read(&mut [0]).unwrap(), 0);
    assert_eq!(fake.subscription(), 0);
}

#[test]
fn bus_disconnect_reaches_pending_udisks_wait() {
    let Some(bus) = bus::start() else { return };
    let fake = Udisks::start(bus.address(), "/missing", "/mnt/journey", true).unwrap();
    let wait = std::thread::spawn(move || fake.expect_call("OpenDevice"));
    drop(bus);
    let error = wait.join().unwrap_err();
    let message = error.downcast_ref::<String>().unwrap();
    assert!(message.contains("service failed:"), "{message}");
}
