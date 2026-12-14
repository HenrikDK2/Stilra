use super::*;
use stilra_dbus::testing::TestBus;

const NO_OWNER: &str = "org.freedesktop.DBus.Error.NameHasNoOwner";
const NO_SERVICE: &str = "org.freedesktop.DBus.Error.ServiceUnknown";

#[test]
fn dormant_authority_is_activated_once_and_its_unique_owner_is_resolved() {
    for outcome in 0..4 {
        let mut methods = Vec::new();
        let owner = authority_owner(|request| {
            methods.push(request.member.clone().unwrap());
            match methods.len() {
                1 => Ok(request.error(NO_OWNER, "not running")),
                2 => {
                    assert_eq!(request.body, [Value::String(SERVICE.into()), Value::U32(0)]);
                    match outcome {
                        0 => Ok(request.reply(vec![Value::U32(1)])),
                        1 => Ok(request.reply(vec![Value::U32(2)])),
                        2 => Ok(request.error(NO_SERVICE, "metadata unavailable")),
                        _ => Err(io::ErrorKind::TimedOut.into()),
                    }
                }
                3 => Ok(request.reply(vec![Value::String(":1.77".into())])),
                _ => panic!("activation must not loop"),
            }
        })
        .unwrap();
        assert_eq!(owner.as_deref(), Some(":1.77"));
        assert_eq!(
            methods,
            ["GetNameOwner", "StartServiceByName", "GetNameOwner"]
        );
    }
}

#[test]
fn failed_activation_without_an_owner_preserves_the_transport_error() {
    for kind in [io::ErrorKind::TimedOut, io::ErrorKind::ConnectionReset] {
        let mut methods = Vec::new();
        let error = authority_owner(|request| {
            methods.push(request.member.clone().unwrap());
            match methods.len() {
                1 | 3 => Ok(request.error(NO_OWNER, "not running")),
                2 => Err(kind.into()),
                _ => panic!("activation must not loop"),
            }
        })
        .unwrap_err();
        assert_eq!(error.kind(), kind);
        assert_eq!(
            methods,
            ["GetNameOwner", "StartServiceByName", "GetNameOwner"]
        );
    }
}

#[test]
fn only_name_has_no_owner_allows_authority_activation() {
    for name in [NO_SERVICE, "org.freedesktop.DBus.Error.AccessDenied", ""] {
        let mut calls = 0;
        let owner = authority_owner(|request| {
            calls += 1;
            assert_eq!(calls, 1, "unrelated failures must not activate anything");
            Ok(if name.is_empty() {
                request.reply(vec![Value::String(SERVICE.into())])
            } else {
                request.error(name, "private remote detail")
            })
        })
        .unwrap();
        assert!(owner.is_none());
    }
}

#[test]
fn existing_authority_on_a_private_bus_is_pinned_without_activation() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut authority = private.peer();
    let serial = authority.bus.request_name(SERVICE, 0).unwrap();
    let name_reply = authority.reply(serial);
    assert_eq!(name_reply.body, [Value::U32(1)]);
    let expected = name_reply.destination.unwrap();
    let mut client = private.peer();
    let mut pending = VecDeque::new();
    let mut methods = Vec::new();
    let owner = authority_owner(|request| {
        methods.push(request.member.clone().unwrap());
        call(&mut client.bus, request, BUS_NAME, &mut pending)
    })
    .unwrap();
    assert_eq!(owner.as_deref(), Some(expected.as_str()));
    assert_eq!(methods, ["GetNameOwner"]);
}

#[test]
fn absent_optional_authority_on_a_private_bus_stays_absent_without_a_loop() {
    let Some(private) = TestBus::start() else {
        return;
    };
    let mut client = private.peer();
    let mut pending = VecDeque::new();
    let mut methods = Vec::new();
    let owner = authority_owner(|request| {
        methods.push(request.member.clone().unwrap());
        assert!(
            methods.len() <= 3,
            "optional service activation must be bounded"
        );
        call(&mut client.bus, request, BUS_NAME, &mut pending)
    })
    .unwrap();
    assert!(owner.is_none());
    assert_eq!(
        methods,
        ["GetNameOwner", "StartServiceByName", "GetNameOwner"]
    );
}
