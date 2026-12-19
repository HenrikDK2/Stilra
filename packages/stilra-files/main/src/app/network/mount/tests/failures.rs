use super::*;

const ALREADY_MOUNTED: &str = "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code17";

#[test]
fn mount_errors_finish_without_lookup_and_discard_remote_text() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    fixture
        .daemon
        .bus
        .send(fixture.call.error(
            "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code14",
            "synthetic-private-server-response",
        ))
        .unwrap();
    let reply = fixture
        .client
        .receive(|message| message.reply_serial == Some(fixture.call.serial));
    let Some(Event::Failed { request: 9, error }) = fixture.dispatch(&reply) else {
        panic!("expected mount failure");
    };
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert!(
        error
            .to_string()
            .contains("account details and share permissions")
    );
    assert!(
        !error
            .to_string()
            .contains("synthetic-private-server-response")
    );
    assert_eq!(errors::reason(&error), "access_denied");
    assert_eq!(errors::gio_code(&error), Some(14));
    assert!(fixture.service.next_deadline().is_none());
    assert!(fixture.dispatch(&reply).is_none());
}

#[test]
fn bus_routing_errors_require_the_pending_serial_and_finish_the_request() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    // This isolated bus has only the fixture's two peers. A missing destination
    // produces a genuine bus-origin routing error without any network access.
    let serial = fixture
        .client
        .bus
        .send(Message::call(
            ":999.999",
            TRACKER_PATH,
            TRACKER,
            "LookupMount",
            vec![protocol::spec(
                &fixture.service.active.as_ref().unwrap().location,
            )],
        ))
        .unwrap();
    fixture.service.active.as_mut().unwrap().phase = Phase::Resolve(serial);
    let mut reply = fixture
        .client
        .receive(|message| message.reply_serial == Some(serial));
    assert_eq!(reply.kind, Kind::Error);
    assert_eq!(reply.sender.as_deref(), Some(BUS));
    reply.reply_serial = Some(serial + 1);
    assert!(fixture.dispatch(&reply).is_none());
    reply.reply_serial = Some(serial);
    assert!(matches!(
        fixture.dispatch(&reply),
        Some(Event::Failed { error, .. }) if error.kind() == io::ErrorKind::NotConnected
    ));
    assert!(fixture.service.next_deadline().is_none());
}

#[test]
fn only_the_exact_gio_already_mounted_error_allows_lookup() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    let location = fixture.service.active.as_ref().unwrap().location.clone();
    let mut reply = fixture.call.error(ALREADY_MOUNTED, "Already mounted");
    reply.sender = Some(":999.999".into());
    assert!(fixture.dispatch(&reply).is_none());
    assert!(matches!(
        fixture.service.active.as_ref().unwrap().phase,
        Phase::Mount(_)
    ));
    reply.sender = None;
    fixture.daemon.bus.send(reply).unwrap();
    let reply = fixture
        .client
        .receive(|message| message.reply_serial == Some(fixture.call.serial));
    assert!(fixture.dispatch(&reply).is_none());
    let due = fixture.service.next_deadline().unwrap();
    fixture
        .service
        .expire(&mut fixture.client.bus, due)
        .unwrap();
    let lookup = fixture
        .daemon
        .receive(|message| message.member.as_deref() == Some("LookupMount"));
    let mount_path = test_gvfs_root().join("shared");
    fixture
        .daemon
        .bus
        .send(lookup.reply(vec![record(&location, mount_path.to_str().unwrap())]))
        .unwrap();
    let reply = fixture.client.reply(lookup.serial);
    assert!(matches!(
        fixture.dispatch(&reply),
        Some(Event::Ready { .. })
    ));
}

#[test]
fn error_identity_mapping_does_not_use_bodies_or_code_suffixes() {
    let call = Message::bus("Unused", Vec::new());
    for (name, kind, reason) in [
        (
            "org.freedesktop.DBus.Error.AccessDenied",
            io::ErrorKind::PermissionDenied,
            "bus_access_denied",
        ),
        (
            "org.freedesktop.DBus.Error.NoReply",
            io::ErrorKind::TimedOut,
            "bus_timeout",
        ),
        (
            "org.freedesktop.DBus.Error.ServiceUnknown",
            io::ErrorKind::NotConnected,
            "service_unavailable",
        ),
        (
            "org.freedesktop.DBus.Error.UnknownMethod",
            io::ErrorKind::Unsupported,
            "protocol_unsupported",
        ),
        (
            "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code24",
            io::ErrorKind::TimedOut,
            "network_timeout",
        ),
        (
            "org.example.PrivateDetails.Code17",
            io::ErrorKind::Other,
            "remote_failure",
        ),
    ] {
        let reply = call.error(name, "synthetic-private-server-response");
        let error = errors::remote(&reply);
        assert_eq!(error.kind(), kind);
        assert_eq!(errors::reason(&error), reason);
        assert!(
            !error
                .to_string()
                .contains("synthetic-private-server-response")
        );
        assert!(!errors::already_mounted(&reply));
    }
    assert!(errors::already_mounted(&call.error(ALREADY_MOUNTED, "")));
    assert!(!errors::already_mounted(&call.error(
        "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code017",
        ""
    )));
}

#[test]
fn diagnostic_gio_codes_are_small_canonical_numbers_from_the_exact_domain() {
    let call = Message::bus("Unused", Vec::new());
    let prefix = "org.gtk.GDBus.UnmappedGError.Quark._g_2dio_2derror_2dquark.Code";
    for (suffix, expected) in [
        ("0", Some(0)),
        ("999", Some(999)),
        ("017", None),
        ("-1", None),
        ("1234", None),
    ] {
        let error = errors::remote(&call.error(&format!("{prefix}{suffix}"), "private"));
        assert_eq!(errors::gio_code(&error), expected);
        assert!(!error.to_string().contains("private"));
    }
    assert_eq!(
        errors::gio_code(&errors::remote(&call.error("org.example.Code14", ""))),
        None
    );
}
