//! Scripted fakes played against a stand-in for the Stilra client that talks to them.

use std::thread::JoinHandle;
use stilra_dbus::testing::TestBus;
use stilra_dbus::{Message, Value};
use stilra_fakes::bus::Peer;
use stilra_fakes::netsecrets::{self, Profile, Update};
use stilra_fakes::polkit::{self, Authority};
use stilra_fakes::value::{path, properties, string, string_map, text, variant};
use stilra_fakes::{keyring, prompter};

fn ask(
    peer: &mut Peer,
    name: &str,
    path_: &str,
    interface: &str,
    member: &str,
    body: Vec<Value>,
) -> Message {
    let serial = peer
        .send(Message::call(name, path_, interface, member, body))
        .unwrap();

    peer.reply_to(serial).unwrap()
}

fn spawn<R: Send + 'static>(
    address: &str,
    work: impl FnOnce(Peer) -> R + Send + 'static,
) -> JoinHandle<R> {
    let address = address.to_owned();

    std::thread::spawn(move || work(Peer::connect(&address).unwrap()))
}

#[test]
fn polkit_registers_an_agent_and_collects_its_answer() {
    let Some(bus) = TestBus::start() else { return };
    let mut authority = Authority::start(bus.address()).unwrap();
    let agent = spawn(bus.address(), |mut peer| {
        let session = ask(
            &mut peer,
            polkit::LOGIN,
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetSessionByPID",
            vec![Value::U32(1)],
        );
        assert_eq!(session.body, [path(polkit::SESSION_PATH)]);
        let id = ask(
            &mut peer,
            polkit::LOGIN,
            polkit::SESSION_PATH,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![string("org.freedesktop.login1.Session"), string("Id")],
        );
        assert_eq!(id.body, [variant(string("journey"))]);
        let subject = Value::Struct(vec![
            string("unix-session"),
            properties([("session-id", string("journey"))]),
        ]);
        let body = vec![subject, string("en"), string(polkit::AGENT_PATH)];
        ask(
            &mut peer,
            polkit::AUTHORITY,
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
            "RegisterAuthenticationAgent",
            body,
        );

        let begin = peer.call_from("BeginAuthentication").unwrap();
        assert_eq!(begin.body[4], string("authorize"));
        peer.send(begin.error("org.freedesktop.PolicyKit1.Error.Cancelled", "cancelled"))
            .unwrap();
        ask(
            &mut peer,
            polkit::AUTHORITY,
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
            "UnregisterAuthenticationAgent",
            vec![],
        );
    });

    let registered = authority.serve_registration("journey").unwrap();
    let serial = authority
        .begin_authentication(&registered, "authorize")
        .unwrap();
    let reply = authority.response(serial).unwrap();
    assert_eq!(
        reply.error_name.as_deref(),
        Some("org.freedesktop.PolicyKit1.Error.Cancelled")
    );
    authority.serve_unregister().unwrap();
    agent.join().unwrap();
}

fn keyring_lookup(peer: &mut Peer) {
    let get = peer.call_from("GetSecrets").unwrap();
    let secrets = "/org/freedesktop/secrets";
    let mut exchange = stilra_fakes::exchange::Exchange::session().unwrap();
    let open = ask(
        peer,
        keyring::NAME,
        secrets,
        "org.freedesktop.Secret.Service",
        "OpenSession",
        vec![
            string(keyring::ALGORITHM),
            variant(stilra_fakes::value::bytes(exchange.public_key())),
        ],
    );
    assert_eq!(open.body[1], path(keyring::SESSION));
    exchange
        .derive(&keyring::public_key(&open.body[0]))
        .unwrap();
    let query = string_map([("connection-uuid", "stored"), ("setting-name", "vpn")]);
    let found = ask(
        peer,
        keyring::NAME,
        secrets,
        "org.freedesktop.Secret.Service",
        "SearchItems",
        vec![query],
    );
    let Value::Array(_, items) = &found.body[0] else {
        panic!("{found:?}")
    };

    assert_eq!(items, &[path(keyring::ITEM)]);
    let attributes = ask(
        peer,
        keyring::NAME,
        keyring::ITEM,
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![string("org.freedesktop.Secret.Item"), string("Attributes")],
    );
    assert_eq!(
        attributes.body,
        [variant(string_map([("setting-key", "password")]))]
    );
    let secret = ask(
        peer,
        keyring::NAME,
        keyring::ITEM,
        "org.freedesktop.Secret.Item",
        "GetSecret",
        vec![path(keyring::SESSION)],
    );
    keyring::check_secret(&exchange, &secret.body[0], "stored-secret").unwrap();
    let vpn = properties([("secrets", string_map([("password", "stored-secret")]))]);

    peer.send(get.reply(vec![stilra_fakes::value::sections([("vpn", vpn)])]))
        .unwrap();
}

fn profile_update(peer: &mut Peer) {
    let nm = netsecrets::NM;
    let profile = Profile::new("missing").openvpn().username(None);
    let wanted = Profile {
        username: Some("typed-user".into()),
        ..profile.clone()
    };

    let body = vec![string("org.freedesktop.NetworkManager.Settings.Connection")];
    ask(
        peer,
        nm,
        netsecrets::PROFILE_PATH,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        body,
    );
    ask(
        peer,
        nm,
        netsecrets::PROFILE_PATH,
        "org.freedesktop.NetworkManager.Settings.Connection",
        "GetSettings",
        vec![],
    );
    let flags = Value::U32(0x41);
    let args = properties([("version-id", Value::U64(7))]);
    ask(
        peer,
        nm,
        netsecrets::PROFILE_PATH,
        "org.freedesktop.NetworkManager.Settings.Connection",
        "Update2",
        vec![wanted.settings(), flags, args],
    );
    ask(
        peer,
        nm,
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        vec![],
    );
}

#[test]
fn network_manager_and_keyring_serve_a_stored_vpn_secret_and_a_profile_update() {
    let Some(bus) = TestBus::start() else { return };
    let mut nm = Peer::connect(bus.address()).unwrap();
    nm.claim(netsecrets::NM).unwrap();
    nm.claim(keyring::NAME).unwrap();
    let agent = spawn(bus.address(), |mut peer| {
        let nm = netsecrets::NM;
        ask(
            &mut peer,
            nm,
            "/org/freedesktop/NetworkManager/AgentManager",
            "org.freedesktop.NetworkManager.AgentManager",
            "RegisterWithCapabilities",
            vec![string("org.stilra.NetworkAgent"), Value::U32(1)],
        );
        keyring_lookup(&mut peer);
        profile_update(&mut peer);
    });

    let registered = netsecrets::register(&mut nm).unwrap();
    let serial = netsecrets::get_secrets(
        &mut nm,
        &registered,
        &Profile::new("stored"),
        &["password"],
        0,
    )
    .unwrap();
    keyring::stored_password(&mut nm, serial).unwrap();
    netsecrets::expect_secret(&mut nm, serial, "stored-secret").unwrap();
    let mut profile = Profile::new("missing").openvpn().username(None);
    netsecrets::username_update(&mut nm, &mut profile, &Update::default()).unwrap();
    assert_eq!(profile.username.as_deref(), Some("typed-user"));
    agent.join().unwrap();
}

#[test]
fn prompter_calls_round_trip_with_the_exchange_text_untouched() {
    let Some(bus) = TestBus::start() else { return };
    let mut prompter_side = Peer::connect(bus.address()).unwrap();
    prompter_side.claim(prompter::NAME).unwrap();
    let service = std::thread::spawn(move || {
        let begin = prompter_side.call_from("BeginPrompting").unwrap();
        prompter_side.send(begin.reply(vec![])).unwrap();
        let ready = |peer: &mut Peer, to: &str, reply: &str, exchange: &str| {
            let body = vec![string(reply), properties([]), string(exchange)];
            let call = Message::call(
                to,
                "/org/gnome/keyring/Prompt/p1",
                "org.gnome.keyring.internal.Prompt",
                "PromptReady",
                body,
            );
            let serial = peer.send(call).unwrap();
            peer.reply_to(serial).unwrap();
        };

        let client = begin.sender.clone().unwrap();
        ready(&mut prompter_side, &client, "", "[sx-aes-1]\npublic=AA==\n");
        let perform = prompter_side.call_from("PerformPrompt").unwrap();
        prompter_side.send(perform.reply(vec![])).unwrap();
        assert_eq!(text(&perform.body[1]), "password");
        assert!(text(&perform.body[3]).starts_with("[sx-aes-1]\npublic="));
        ready(
            &mut prompter_side,
            &client,
            "yes",
            "[sx-aes-1]\nsecret=AA==\n",
        );
    });

    let mut gnome = Peer::connect(bus.address()).unwrap();
    prompter::wait_owned(&mut gnome, prompter::NAME).unwrap();
    let serial = prompter::begin_prompting(&mut gnome, prompter::CALLBACK).unwrap();
    let first = prompter::ready(&mut gnome).unwrap();
    gnome.reply_to(serial).unwrap();
    assert_eq!(first.reply, "");
    assert!(first.exchange.starts_with("[sx-aes-1]\npublic="));
    let ours = "[sx-aes-1]\npublic=AQ==\n";
    prompter::perform(&mut gnome, prompter::CALLBACK, false, ours).unwrap();
    let done = prompter::ready(&mut gnome).unwrap();
    assert_eq!(done.reply, "yes");
    assert_eq!(done.exchange, "[sx-aes-1]\nsecret=AA==\n");
    service.join().unwrap();
}
