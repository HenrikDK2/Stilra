use super::*;
use stilra_dbus::Type;

mod flow;

fn settings(setting: &str, values: Vec<(String, Value)>) -> Value {
    let connection = Value::dict_sv([
        ("uuid".into(), Value::String("fixture-uuid".into())),
        ("id".into(), Value::String("Fixture network".into())),
    ]);
    profile::dict(
        Type::Basic('s'),
        connection.ty(),
        [
            (Value::String("connection".into()), connection),
            (Value::String(setting.into()), Value::dict_sv(values)),
        ],
    )
}

fn eap(identity: &str, flags: u32, password: Option<&str>) -> Value {
    let mut values = vec![
        ("identity".into(), Value::String(identity.into())),
        ("password-flags".into(), Value::U32(flags)),
    ];
    values.extend(password.map(|value| ("password".into(), Value::String(value.into()))));
    settings(profile::EAP, values)
}

fn vpn(remote: &str) -> Value {
    settings(
        profile::VPN,
        vec![
            (
                "service-type".into(),
                Value::String(super::super::openvpn::SERVICE.into()),
            ),
            (
                "data".into(),
                profile::dict_ss([
                    ("remote".into(), remote.into()),
                    ("connection-type".into(), "password".into()),
                    ("password-flags".into(), "1".into()),
                ]),
            ),
        ],
    )
}

fn job(settings: &Value, setting: &str) -> Job {
    let (uuid, name, request) =
        get_request(settings, "/profile/one", setting, &[], ALLOW_INTERACTION).unwrap();
    let mut call = Message::call(":1.2", PATH, AGENT, "GetSecrets", vec![]);
    call.serial = 9;
    call.sender = Some(":1.1".into());
    Job {
        calls: vec![call],
        uuid,
        name,
        request,
    }
}

#[test]
fn registration_ignores_unrelated_kind_sender_and_serial() {
    let owner = Some(":1.2");
    let mut call = Message::bus("RegisterWithCapabilities", vec![]);
    call.serial = 7;
    for (kind, sender, serial) in [
        (Kind::Call, ":1.2", 7),
        (Kind::Signal, ":1.2", 7),
        (Kind::Return, ":1.3", 7),
        (Kind::Error, ":1.3", 7),
        (Kind::Return, "org.freedesktop.DBus", 7),
        (Kind::Return, ":1.2", 8),
    ] {
        let mut pending = Some(7);
        let mut reply = call.reply(vec![]);
        reply.kind = kind;
        reply.sender = Some(sender.into());
        reply.reply_serial = Some(serial);
        assert!(!registration_reply(owner, &mut pending, &reply).unwrap());
        assert_eq!(pending, Some(7));
    }

    let mut pending = Some(7);
    let mut reply = call.reply(vec![]);
    reply.sender = Some(":1.2".into());
    assert!(registration_reply(owner, &mut pending, &reply).unwrap());
    assert_eq!(pending, None);

    for sender in [":1.2", "org.freedesktop.DBus"] {
        let mut pending = Some(7);
        let mut reply = call.error(crate::secret_agent::FAILED, "Fixture registration failure");
        reply.sender = Some(sender.into());
        assert!(registration_reply(owner, &mut pending, &reply).is_err());
        assert_eq!(pending, None);
    }
}

#[test]
fn registration_ignores_replies_without_an_owner_or_sender() {
    for (owner, sender) in [
        (None, Some("org.freedesktop.DBus")),
        (None, None),
        (Some(":1.2"), None),
    ] {
        for kind in [Kind::Return, Kind::Error] {
            let mut pending = Some(7);
            let mut reply = Message::bus("RegisterWithCapabilities", vec![]);
            reply.kind = kind;
            reply.reply_serial = Some(7);
            reply.sender = sender.map(str::to_owned);
            assert!(!registration_reply(owner, &mut pending, &reply).unwrap());
            assert_eq!(pending, Some(7));
        }
    }
}

#[test]
fn registration_accepts_the_broker_when_it_is_the_expected_owner() {
    for kind in [Kind::Return, Kind::Error] {
        let mut pending = Some(7);
        let mut reply = Message::bus("RegisterWithCapabilities", vec![]);
        reply.kind = kind;
        reply.reply_serial = Some(7);
        reply.sender = Some("org.freedesktop.DBus".into());
        let result = registration_reply(Some("org.freedesktop.DBus"), &mut pending, &reply);
        assert_eq!(result.is_err(), kind == Kind::Error);
        assert_eq!(pending, None);
    }
}

#[test]
fn changed_credentials_identity_and_policy_keep_separate_contexts() {
    let original = job(&eap("account", 1, Some("first")), profile::EAP);
    for changed in [
        eap("other-account", 1, Some("first")),
        eap("account", 2, Some("first")),
        eap("account", 1, Some("second")),
        eap("account", 1, None),
    ] {
        assert!(!original.same_request(&job(&changed, profile::EAP)));
    }
    assert!(original.same_request(&job(&eap("account", 1, Some("first")), profile::EAP)));
    assert!(
        !job(&vpn("first.example.test"), profile::VPN)
            .same_request(&job(&vpn("second.example.test"), profile::VPN))
    );

    let wifi = "802-11-wireless-security";
    let mode = |value: &str| settings(wifi, vec![("key-mgmt".into(), Value::String(value.into()))]);
    assert!(!job(&mode("wpa-psk"), wifi).same_request(&job(&mode("none"), wifi)));
}

#[test]
fn active_changes_never_replace_the_original_request_context() {
    let mut active = job(&eap("account", 1, None), profile::EAP);
    let Request::Get(get) = &mut active.request else {
        unreachable!()
    };
    get.identity = Some("edited-account".into());
    get.values.insert("password".into(), "typed-answer".into());
    get.fields.required[0].label = "Updated form".into();

    assert!(active.same_request(&job(&eap("account", 1, None), profile::EAP)));
    assert!(!active.same_request(&job(
        &eap("edited-account", 1, Some("typed-answer")),
        profile::EAP
    )));

    let mut active = job(&vpn("first.example.test"), profile::VPN);
    let Request::Get(get) = &mut active.request else {
        unreachable!()
    };
    get.openvpn.take();
    assert!(active.same_request(&job(&vpn("first.example.test"), profile::VPN)));
}

#[test]
fn pending_secret_copies_in_request_context() {
    let settings = eap("account", 1, None);
    let profile = Profile::parse(&settings).unwrap();
    let fields = profile.request(profile::EAP, &[]).unwrap();
    let values = Secrets::from([("password".into(), "synthetic-erasure-canary".into())]);
    let vpn = super::super::openvpn::OpenVpn {
        data: values.clone(),
    };
    let first = Context::new(
        &fields,
        &values,
        Some(&vpn),
        Some("synthetic-erasure-canary"),
    );
    let second = Context::new(
        &fields,
        &values,
        Some(&vpn),
        Some("synthetic-erasure-canary"),
    );
    assert!(first == second);
}
