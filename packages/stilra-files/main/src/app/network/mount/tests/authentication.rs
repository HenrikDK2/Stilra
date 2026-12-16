use super::*;

#[test]
fn authentication_requires_a_verified_backend_at_the_exact_callback() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://192.0.2.1/");
    let mut wrong = fixture.password_call();
    wrong.path = Some("/org/stilra/Files/Network/unknown".into());
    fixture.daemon.bus.send(wrong).unwrap();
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
    assert!(
        fixture
            .service
            .active
            .as_ref()
            .unwrap()
            .authentication
            .is_none()
    );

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
    let verification = fixture
        .service
        .active
        .as_ref()
        .unwrap()
        .authentication
        .as_ref()
        .unwrap()
        .verification
        .unwrap();
    let reply = fixture.client.reply(verification);
    let event = fixture
        .service
        .message(&mut fixture.client.bus, &reply)
        .unwrap();
    assert!(
        matches!(event, Some(Event::Failed { error, .. }) if error.kind() == io::ErrorKind::PermissionDenied)
    );
    let reply = fixture.daemon.reply(serial);
    assert_eq!(reply.body[1], Value::Bool(true));
    assert_eq!(reply.body[2], Value::String(String::new()));
}

fn pending(fixture: &mut Fixture) -> u32 {
    let serial = fixture.daemon.bus.send(fixture.password_call()).unwrap();
    let mut call = fixture
        .client
        .receive(|message| message.member.as_deref() == Some("AskPassword"));
    call.body.clear();
    let active = fixture.service.active.as_mut().unwrap();
    // The test injects the state after identity verification. It exercises the
    // real reply wire without disabling dumps for the entire parallel test process.
    active.sender = call.sender.clone();
    active.authentication = Some(Authentication {
        call,
        prompt: None,
        challenge: 13,
        verification: None,
        flags: 1 | 2 | 4 | 16,
    });
    serial
}

#[test]
fn password_replies_are_typed_and_stale_answers_cannot_release_credentials() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    let serial = pending(&mut fixture);
    fixture
        .service
        .answer(&mut fixture.client.bus, 8, 13, Answer::Anonymous)
        .unwrap();
    fixture
        .service
        .answer(&mut fixture.client.bus, 9, 12, Answer::Anonymous)
        .unwrap();
    assert!(
        fixture
            .service
            .active
            .as_ref()
            .unwrap()
            .authentication
            .is_some()
    );
    let mut password = SecretInput::new(64);
    assert!(password.replace(0..0, "synthetic-test-secret"));
    let answer = Answer::Credentials {
        username: "reader".into(),
        domain: "OFFICE".into(),
        password,
    };
    fixture
        .service
        .answer(&mut fixture.client.bus, 9, 13, answer)
        .unwrap();
    let mut reply = fixture.daemon.reply(serial);
    assert_eq!(
        reply
            .body
            .iter()
            .map(|value| value.ty().signature())
            .collect::<String>(),
        "bbsssbu"
    );
    assert_eq!(
        reply.body,
        vec![
            Value::Bool(true),
            Value::Bool(false),
            Value::String("synthetic-test-secret".into()),
            Value::String("reader".into()),
            Value::String("OFFICE".into()),
            Value::Bool(false),
            Value::U32(0),
        ]
    );
    reply.erase_body();
    assert!(
        fixture
            .service
            .active
            .as_ref()
            .unwrap()
            .authentication
            .is_none()
    );
}

#[test]
fn cancellation_aborts_pending_and_late_authentication() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://nas/shared");
    let serial = pending(&mut fixture);
    fixture.service.cancel(&mut fixture.client.bus, 9).unwrap();
    let reply = fixture.daemon.reply(serial);
    assert_eq!(reply.body[1], Value::Bool(true));
    assert_eq!(reply.body[2], Value::String(String::new()));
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
    assert_eq!(fixture.daemon.reply(serial).body[1], Value::Bool(true));
}

#[test]
fn browse_server_after_verified_guest_sign_in_requests_share_listing() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut fixture = Fixture::mounting(&private, "smb://192.0.2.1/");
    let serial = pending(&mut fixture);
    fixture
        .service
        .answer(&mut fixture.client.bus, 9, 13, Answer::Anonymous)
        .unwrap();
    let reply = fixture.daemon.reply(serial);
    assert_eq!(reply.body[5], Value::Bool(true));
    let server = Location::parse("smb://192.0.2.1/").unwrap();
    assert!(matches!(
        fixture.mounted(record(&server, "")),
        Some(Event::Ready { request: 9, location, path: None }) if location == server
    ));
}
