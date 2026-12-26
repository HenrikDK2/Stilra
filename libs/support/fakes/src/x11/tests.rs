use super::*;

/// A key can arrive while the client waits for a reply.
#[test]
fn events_before_a_reply_are_read_after_it() {
    let (stream, mut server) = UnixStream::pair().unwrap();
    let mut x = X {
        stream,
        deadline: None,
        events: VecDeque::new(),
        base: 0,
        ids: 0,
        root: 1,
        white: 0,
    };
    for kind in [2, 3, 1, 9] {
        let mut packet = [0; 32];
        packet[0] = kind;
        server.write_all(&packet).unwrap();
    }

    x.sync().unwrap();
    let order = [(); 3].map(|()| x.read32().unwrap()[0]);
    assert_eq!(order, [2, 3, 9]);
    assert!(x.payload(&[255; 32]).is_err());
    x.deadline(stilra_test::Deadline::after(std::time::Duration::ZERO));
    assert_eq!(x.whole_reply().unwrap_err().kind(), io::ErrorKind::TimedOut);
}
