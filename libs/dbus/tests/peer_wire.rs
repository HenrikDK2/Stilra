use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener};
use std::time::Duration;
use stilra_dbus::{Connection, Kind, Value};
use stilra_test::Watchdog;

// A scripted peer controls write boundaries and byte order, which dbus-daemon
// normally chooses itself. No scheduler timing is needed on a local socket.
#[test]
fn fragmented_big_endian_reply_then_invalid_boolean() {
    // `accept` and the reads below block; a stuck peer must fail the test.
    let _watchdog = Watchdog::start("peer wire flow", Duration::from_secs(10));
    let name = format!("stilra-dbus-wire-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let listener = UnixListener::bind_addr(&address).unwrap();
    let mut client = Connection::connect(&format!("unix:abstract={name}")).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    let mut auth = Vec::new();
    BufReader::new(&peer).read_until(b'\n', &mut auth).unwrap();
    assert!(auth.starts_with(b"\0AUTH EXTERNAL "));

    peer.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
        .unwrap();
    assert!(client.poll_read().unwrap().is_empty());
    let mut reader = BufReader::new(&peer);
    let mut begin = String::new();
    reader.read_line(&mut begin).unwrap();
    assert_eq!(begin, "BEGIN\r\n");

    // Reply serial (field 5) and body signature (field 8) end at byte 31.
    #[rustfmt::skip]
    let mut frame = vec![
        // Big endian, method return, no flags, version 1.
        b'B', 2, 0, 1,
        // Body length 4, serial 10, header field array length 15.
        0, 0, 0, 4,
        0, 0, 0, 10,
        0, 0, 0, 15,
        // Field 5 (reply serial): variant "u" holding 1.
        5, 1, b'u', 0, 0, 0, 0, 1,
        // Field 8 (signature): variant "g" holding "b".
        8, 1, b'g', 0, 1, b'b', 0,
        // Padding to the 8-byte body boundary.
        0,
        // Body: boolean true.
        0, 0, 0, 1,
    ];
    peer.write_all(&frame[..25]).unwrap();
    assert!(client.poll_read().unwrap().is_empty());
    peer.write_all(&frame[25..]).unwrap();
    let messages = client.poll_read().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].kind, Kind::Return);
    assert_eq!(messages[0].reply_serial, Some(1));
    assert_eq!(messages[0].body, [Value::Bool(true)]);

    // A boolean body of 2 is invalid and must fail the connection.
    *frame.last_mut().unwrap() = 2;
    peer.write_all(&frame).unwrap();
    assert_eq!(
        client.poll_read().unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}
