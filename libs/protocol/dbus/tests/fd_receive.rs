//! A method return that carries a descriptor reaches the caller intact: the client side of
//! `connect_with_fds` negotiates Unix fd passing, receives the rights through dbus-daemon and
//! hands out the same open file the service attached (portal `OpenPipeWireRemote` shape).

use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::Arc,
};

use stilra_dbus::{Connection, Kind, Message, Value, testing::TestBus};
use stilra_test::{Ready, wait_ready};

/// One fd-enabled connection with the messages read but not yet consumed.
struct Peer {
    bus: Connection,
    inbox: Vec<Message>,
}

impl Peer {
    fn connect(address: &str) -> (Self, String) {
        let mut peer = Self {
            bus: Connection::connect_with_fds(address).unwrap(),
            inbox: Vec::new(),
        };

        // Hello has serial 1; its reply names the connection.
        let hello = peer.receive(|message| message.reply_serial == Some(1));

        let [Value::String(name)] = hello.body.as_slice() else {
            panic!("Hello reply {:?}", hello.body);
        };

        let name = name.clone();

        (peer, name)
    }

    fn receive(&mut self, matches: impl Fn(&Message) -> bool) -> Message {
        loop {
            if let Some(index) = self.inbox.iter().position(&matches) {
                return self.inbox.remove(index);
            }

            match wait_ready(std::os::fd::AsFd::as_fd(&self.bus), self.bus.wants_write()) {
                Ready::Writable => self.bus.flush().unwrap(),
                Ready::Readable => self.inbox.extend(self.bus.poll_read().unwrap()),
            }
        }
    }
}

#[test]
fn method_return_hands_the_caller_a_descriptor() {
    let Some(daemon) = TestBus::start() else {
        return;
    };

    let (mut service, service_name) = Peer::connect(daemon.address());
    // Exercise the shared session transport even on daemons that omit ProcessFD.
    let mut client = daemon.session_peer();

    // Several rounds on one connection: rights must stay with their own message.
    for round in 0..4u8 {
        let call = Message::call(&service_name, "/fd", "org.stilra.Test", "Open", vec![]);
        let serial = client.bus.send(call).unwrap();
        let call = service.receive(|message| message.kind == Kind::Call);
        let (mut kept, sent) = UnixStream::pair().unwrap();
        let mut reply = call.reply(vec![Value::String("remote".into()), Value::Fd(0)]);
        reply.fds.push(Arc::new(sent.into()));
        service.bus.send(reply).unwrap();

        let answer = client.receive(|message| message.reply_serial == Some(serial));
        assert_eq!(answer.kind, Kind::Return, "{:?}", answer.body);
        assert_eq!(answer.body[1], Value::Fd(0));
        assert_eq!(
            answer.fds.len(),
            1,
            "round {round}: one descriptor attached"
        );

        // The received descriptor is the other end of the service's socket pair.
        let mut received = UnixStream::from(answer.fds[0].try_clone().unwrap());
        received.write_all(&[round, 0xa5]).unwrap();
        drop(received);
        drop(answer);
        let mut bytes = [0; 2];
        kept.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, [round, 0xa5]);

        // Every copy closed: the pair reports end of file, so no descriptor leaked.
        assert_eq!(
            kept.read(&mut bytes).unwrap(),
            0,
            "round {round}: copy leaked"
        );
    }
}
