#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use stilra_dbus::{
    Kind,
    testing::{ScriptedPeer, TestBus},
};

use super::*;

mod authentication;
mod failures;
mod interoperability;

struct Fixture {
    service: MountService,
    client: ScriptedPeer,
    daemon: ScriptedPeer,
    call: Message,
}

impl Fixture {
    fn dispatch(&mut self, message: &Message) -> Option<Event> {
        self.service.message(&mut self.client.bus, message).unwrap()
    }

    fn mounting(private: &TestBus, uri: &str) -> Self {
        let mut daemon = private.peer();
        let serial = daemon.bus.request_name(DAEMON, 0).unwrap();
        assert_eq!(daemon.reply(serial).body, vec![Value::U32(1)]);
        let mut client = private.session_peer();
        let mut service = MountService::attach_bus(&mut client.bus).unwrap();
        service
            .open(&mut client.bus, 9, Location::parse(uri).unwrap())
            .unwrap();
        let Phase::FindOwner(serial) = service.active.as_ref().unwrap().phase else {
            panic!("expected existing daemon owner lookup");
        };
        let reply = client.reply(serial);
        assert!(service.message(&mut client.bus, &reply).unwrap().is_none());
        let call = daemon.receive(|message| message.member.as_deref() == Some("MountLocation"));
        assert_eq!(
            call.body
                .iter()
                .map(|value| value.ty().signature())
                .collect::<String>(),
            "(aya{sv})(so)"
        );
        Self {
            service,
            client,
            daemon,
            call,
        }
    }

    fn mounted(&mut self, mount: Value) -> Option<Event> {
        self.daemon.bus.send(self.call.reply(Vec::new())).unwrap();
        let reply = self.client.reply(self.call.serial);
        self.service.message(&mut self.client.bus, &reply).unwrap();
        let due = self.service.next_deadline().unwrap();
        self.service.expire(&mut self.client.bus, due).unwrap();
        let lookup = self
            .daemon
            .receive(|message| message.member.as_deref() == Some("LookupMount"));
        self.daemon.bus.send(lookup.reply(vec![mount])).unwrap();
        let reply = self.client.reply(lookup.serial);
        self.service.message(&mut self.client.bus, &reply).unwrap()
    }

    fn password_call(&self) -> Message {
        let Value::Struct(source) = &self.call.body[1] else {
            panic!("mount source")
        };
        let [Value::String(destination), Value::Path(path)] = source.as_slice() else {
            panic!("mount source fields")
        };
        Message::call(
            destination,
            path,
            OPERATION,
            "AskPassword",
            vec![
                Value::String("Untrusted server prompt".into()),
                Value::String("guest".into()),
                Value::String("WORKGROUP".into()),
                Value::U32(1 | 2 | 4 | 16),
            ],
        )
    }
}

fn record(location: &Location, fuse: &str) -> Value {
    let Value::Struct(mut spec) = protocol::spec(location) else {
        panic!("mount spec")
    };
    // The returned SMB mount covers the whole share, even for a subdirectory request.
    spec[0] = Value::Bytes(b"/\0".to_vec());
    let mut fields = vec![
        Value::String(":1.99".into()),
        Value::Path("/org/gtk/vfs/mount/1".into()),
    ];
    fields.extend((0..6).map(|_| Value::String(String::new())));
    fields.extend([
        Value::Bool(true),
        Value::Bytes(format!("{fuse}\0").into_bytes()),
        Value::Struct(spec),
        Value::Bytes(b"/\0".to_vec()),
    ]);
    let result = Value::Struct(fields);
    assert_eq!(result.ty().signature(), "(sossssssbay(aya{sv})ay)");
    result
}

fn test_gvfs_root() -> PathBuf {
    stilra_os_api::xdg::runtime_dir()
        .map(|dir| dir.join("gvfs"))
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".gvfs"))
        })
        .expect("XDG_RUNTIME_DIR or HOME")
}

#[test]
fn shares_return_the_tracker_path_and_browse_mounts_have_no_local_path() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/Shared%20Files/Documents");
    let location = fixture.service.active.as_ref().unwrap().location.clone();
    let actual_path =
        test_gvfs_root().join("smb-share:domain=OFFICE,server=nas,share=shared%20files");
    let actual = actual_path.to_str().unwrap();
    let Some(Event::Ready { request, path, .. }) = fixture.mounted(record(&location, actual))
    else {
        panic!("expected mounted share");
    };
    assert_eq!(request, 9);
    assert_eq!(path, Some(actual_path.join("Documents")));
    assert!(fixture.service.next_deadline().is_none());
    drop(fixture);
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/");
    let location = fixture.service.active.as_ref().unwrap().location.clone();
    assert!(matches!(
        fixture.mounted(record(&location, "")),
        Some(Event::Ready { path: None, .. })
    ));
}

#[test]
fn tracker_records_reject_wrong_shares_and_invalid_fuse_paths() {
    let location = Location::parse("smb://nas/shared/docs").unwrap();
    let wrong = Location::parse("smb://nas/private").unwrap();
    assert!(protocol::mounted(&[record(&wrong, "/run/user/1000/gvfs/share")], &location).is_err());
    for path in [
        "relative/gvfs/share",
        "/tmp/share",
        "/tmp/gvfs/share",
        "/etc/.gvfs/share",
        "/run/user/1000/gvfs/../private",
    ] {
        assert!(
            protocol::mounted_in(
                &[record(&location, path)],
                &location,
                Some(std::path::Path::new("/run/user/1000")),
                Some(std::path::Path::new("/home/example")),
            )
            .is_err(),
            "{path}"
        );
    }
    let error = protocol::mounted(&[record(&location, "")], &location).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn timeout_and_cancel_retire_callbacks_and_ignore_late_mount_completion() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    let deadline = fixture.service.active.as_ref().unwrap().deadline;
    let event = fixture
        .service
        .expire(&mut fixture.client.bus, deadline)
        .unwrap();
    assert!(
        matches!(event, Some(Event::Failed { request: 9, error }) if error.kind() == io::ErrorKind::TimedOut)
    );
    assert!(fixture.service.next_deadline().is_none());
    let serial = fixture.daemon.bus.send(fixture.password_call()).unwrap();
    let call = fixture
        .client
        .receive(|message| message.member.as_deref() == Some("AskPassword"));
    assert!(
        fixture
            .service
            .message(&mut fixture.client.bus, &call)
            .unwrap()
            .is_none()
    );
    let reply = fixture.daemon.reply(serial);
    assert_eq!(reply.body[1], Value::Bool(true));
    fixture
        .daemon
        .bus
        .send(fixture.call.reply(Vec::new()))
        .unwrap();
    let reply = fixture.client.reply(fixture.call.serial);
    assert!(
        fixture
            .service
            .message(&mut fixture.client.bus, &reply)
            .unwrap()
            .is_none()
    );
}

#[test]
fn daemon_owner_loss_fails_the_pending_request() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    let serial = fixture
        .daemon
        .bus
        .send(Message::bus(
            "ReleaseName",
            vec![Value::String(DAEMON.into())],
        ))
        .unwrap();
    fixture.daemon.reply(serial);
    let signal = fixture.client.receive(|message| {
        message.kind == Kind::Signal && message.member.as_deref() == Some("NameOwnerChanged")
            && matches!(message.body.as_slice(), [Value::String(name), Value::String(old), _] if name == DAEMON && !old.is_empty())
    });
    let event = fixture
        .service
        .message(&mut fixture.client.bus, &signal)
        .unwrap();
    assert!(matches!(event, Some(Event::Failed { request: 9, .. })));
    assert!(fixture.service.next_deadline().is_none());
}
