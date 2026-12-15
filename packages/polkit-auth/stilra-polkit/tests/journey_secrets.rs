//! The NetworkManager secret agent (`stilra-polkit --network`) against a private
//! NetworkManager and Secret Service (`stilra_fakes::netsecrets`, `stilra_fakes::keyring`) on
//! a private bus: stored secrets without a prompt, SaveSecrets, a locked keyring,
//! re-registration, duplicate and system-only requests, Escape and NetworkManager
//! cancellation, and a prompt without a keyring. Output scale 1.15, as in the Python case.
//!
//! OpenVPN prompts are not covered: the agent finds `nm-openvpn-auth-dialog` only through
//! the build-time `STILRA_OPENVPN_AUTH_DIALOG`, which `scripts/dev/sandbox` does not pass,
//! so every OpenVPN request here answers NoSecrets. The agent's keyring prompter child
//! inherits the fixture's WAYLAND_SOCKET and keeps a closed prompt mapped until both exit,
//! so the prompt is checked gone after the agent stops.

use std::io::Result;
use stilra_dbus::{Kind, testing::TestBus};
use stilra_fakes::bus::Peer;
use stilra_fakes::keyring::{self, ITEM};
use stilra_fakes::netsecrets::{
    self, AGENT, Agent, NM, Profile, expect_error, expect_secret, get_secrets,
};

use stilra_journey::{
    Clock, Control, Frame, Journey, Meta, Options, Rect, frame, lockgreet, lockgreet::Worker,
};

const NETWORK_SECRETS: Meta = Meta {
    name: "network_secrets",
    risk: "The network secret agent does not register or re-register after a \
           NetworkManager restart, prompts for or misreads stored secrets, answers a locked \
           keyring with anything but NoSecrets, does not store saved secrets, answers a \
           duplicate or system-only request wrongly, does not cancel both requests on \
           Escape or close on CancelGetSecrets, loses the typed secret without a keyring, \
           or leaves its prompt on screen, or stops after one prompt's overlay fails",
    doc: "docs/usage/session.md#polkit-agent",
    paths: &[
        "packages/polkit-auth/stilra-polkit/src/network.rs",
        "packages/polkit-auth/stilra-polkit/src/network",
        "libs/services/network/src/secret_agent.rs",
        "libs/services/network/src/secret_agent",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey network_secrets.py and vpn_prompt.py unavailable_keyring \
               (case polkit) for plain secrets: register, stored secret, SaveSecrets, locked \
               keyring, duplicate/system-only/Escape, reauthentication cancel, missing \
               keyring, re-register; OpenVPN steps (vpn_form, denied identity, reuse, \
               remembered username, challenges), movable_vpn and pointer feedback not ported",
};

const WHOLE: Rect = [0, 0, 1280, 800];

/// NetworkManager and the Secret Service: one peer owning both names.
struct Fakes {
    peer: Peer,
    agent: Option<Agent>,
}

impl Fakes {
    fn agent(&self) -> &Agent {
        self.agent.as_ref().expect("the agent registered")
    }
}

type Service = Worker<Fakes>;

fn fakes(address: &str) -> Service {
    let mut peer = Peer::connect(address).expect("connect the fakes");
    peer.claim(NM).expect("own NetworkManager");
    peer.claim(keyring::NAME).expect("own the Secret Service");

    Worker::start(Fakes { peer, agent: None })
}

fn error_is(peer: &mut Peer, serial: u32, name: &str) -> Result<()> {
    assert_eq!(expect_error(peer, serial)?, format!("{AGENT}.{name}"));
    Ok(())
}

/// The agent connects to the compositor per prompt, and the fixture's WAYLAND_SOCKET serves
/// one connection, so every prompt needs its own agent; each registers on start.
fn launch(journey: &mut Journey, service: &Service, address: &str) -> usize {
    let env = [
        ("DBUS_SESSION_BUS_ADDRESS", address),
        ("DBUS_SYSTEM_BUS_ADDRESS", address),
        ("WAYLAND_DEBUG", "client"),
    ];
    let agent = journey.launch_env(env!("CARGO_BIN_EXE_stilra-polkit"), &["--network"], &env);
    service.run(journey, "the agent to register", |fakes| {
        fakes.agent = Some(netsecrets::register(&mut fakes.peer)?);
        Ok(0)
    });

    agent
}

fn stop(journey: &mut Journey, agent: usize) {
    journey.app(agent).terminate();
    assert!(journey.until_exit(agent), "the agent exits 0 on SIGTERM");
}

/// The prompt drawn as one horizontally centred card holding the keyboard; returns the
/// shown frame and the card.
fn shown(journey: &mut Journey, agent: usize, idle: &Frame) -> (Frame, Rect) {
    journey.until("the prompt to take the keyboard", |journey| {
        lockgreet::keyboard_entered(journey.app(agent))
    });
    let shown = journey.until_frame("the prompt to show", |frame| {
        frame::differs(frame, idle, WHOLE, 20)
    });
    let card = frame::changed(idle, &shown, 2).expect("the prompt drew");
    let middle = card[0] + card[2] / 2;
    assert!(
        (middle - 640).abs() <= 2 && card[2] < 1000,
        "the prompt is one centred card: {card:?}"
    );

    (shown, card)
}

fn closed(journey: &mut Journey, idle: &Frame) {
    journey.until_frame("the prompt to close", |frame| {
        !frame::differs(frame, idle, WHOLE, 2)
    });
}

/// Requests answered without a prompt: a stored secret, SaveSecrets, a locked keyring, and
/// re-registration after a NetworkManager restart.
fn quiet(journey: &mut Journey, service: &Service, idle: &Frame) {
    service.run(journey, "stored secrets without a prompt", |fakes| {
        let agent = fakes.agent().clone();
        let peer = &mut fakes.peer;

        let serial = get_secrets(peer, &agent, &Profile::new("stored"), &["password"], 0)?;
        keyring::stored_password(peer, serial)?;
        expect_secret(peer, serial, "stored-secret")?;

        let edited = Profile::new("missing").password("edited-secret");
        let serial = netsecrets::save_secrets(peer, &agent, &edited)?;
        keyring::store(peer, "missing", "edited-secret", None)?;
        assert_eq!(peer.reply_to(serial)?.kind, Kind::Return);

        let serial = get_secrets(peer, &agent, &Profile::new("locked"), &["password"], 0)?;
        keyring::search(peer, "locked", &[], Some(serial), &[ITEM])?;
        error_is(peer, serial, "NoSecrets")?;

        peer.release(NM)?;
        peer.claim(NM)?;
        netsecrets::reregister(peer, &agent)?;
        Ok(0)
    });
    assert!(!frame::differs(&journey.frame(), idle, WHOLE, 2));
}

/// Mandatory reauthentication prompts despite a supplied password; NetworkManager's
/// CancelGetSecrets closes it.
fn cancelled(journey: &mut Journey, service: &Service, agent: usize, idle: &Frame) {
    let serial = service.run(journey, "a reauthentication request", |fakes| {
        let agent = fakes.agent().clone();
        let profile = Profile::new("missing").password("edited-secret");
        get_secrets(&mut fakes.peer, &agent, &profile, &["password"], 3)
    });
    shown(journey, agent, idle);
    service.run(journey, "the cancellation answers", move |fakes| {
        let agent = fakes.agent().clone();
        let peer = &mut fakes.peer;
        let cancel = netsecrets::cancel_get_secrets(peer, &agent)?;
        error_is(peer, serial, "AgentCanceled")?;
        assert_eq!(peer.reply_to(cancel)?.kind, Kind::Return);
        Ok(0)
    });
}

/// Without a Secret Service the typed secret still connects once.
fn no_keyring(journey: &mut Journey, service: &Service, agent: usize, idle: &Frame) {
    let serial = service.run(journey, "a request without a keyring", |fakes| {
        fakes.peer.release(keyring::NAME)?;
        let agent = fakes.agent().clone();
        get_secrets(
            &mut fakes.peer,
            &agent,
            &Profile::new("missing"),
            &["password"],
            1,
        )
    });
    shown(journey, agent, idle);
    journey.text("typed-secret");
    journey.key("Return");
    service.run(journey, "the typed secret", move |fakes| {
        expect_secret(&mut fakes.peer, serial, "typed-secret")?;
        Ok(0)
    });
}

/// Duplicate requests share one prompt, a system-only request gets NoSecrets, and one
/// Escape cancels both.
fn duplicate(journey: &mut Journey, service: &Service, agent: usize, idle: &Frame) {
    let first = service.run(journey, "a request for a missing secret", |fakes| {
        let agent = fakes.agent().clone();
        let peer = &mut fakes.peer;
        let serial = get_secrets(peer, &agent, &Profile::new("missing"), &["password"], 1)?;
        keyring::search(peer, "missing", &[], Some(serial), &[])?;
        Ok(serial)
    });
    shown(journey, agent, idle);
    let duplicate = service.run(journey, "duplicate and system-only requests", |fakes| {
        let agent = fakes.agent().clone();
        let peer = &mut fakes.peer;
        let profile = Profile::new("missing");
        let duplicate = get_secrets(peer, &agent, &profile, &["password"], 1)?;
        let system = get_secrets(peer, &agent, &profile, &["password"], 0x8000_0000)?;
        error_is(peer, system, "NoSecrets")?;
        Ok(duplicate)
    });
    journey.key("Escape");
    service.run(journey, "both requests cancelled", move |fakes| {
        let peer = &mut fakes.peer;
        netsecrets::activations(peer, false)?;
        error_is(peer, first, "UserCanceled")?;
        error_is(peer, duplicate, "UserCanceled")?;
        Ok(0)
    });
}

/// The compositor connection serves one prompt, so the second prompt's overlay fails: that
/// request is cancelled and the agent still answers the next one.
fn overlay_failure(journey: &mut Journey, service: &Service, agent: usize, idle: &Frame) {
    let first = service.run(journey, "a first request", |fakes| {
        let agent = fakes.agent().clone();
        let peer = &mut fakes.peer;
        let serial = get_secrets(peer, &agent, &Profile::new("missing"), &["password"], 1)?;
        keyring::search(peer, "missing", &[], Some(serial), &[])?;
        Ok(serial)
    });
    shown(journey, agent, idle);
    journey.key("Escape");
    service.run(journey, "the first request cancelled", move |fakes| {
        error_is(&mut fakes.peer, first, "UserCanceled")?;
        Ok(0)
    });
    closed(journey, idle);

    for _ in 0..2 {
        service.run(journey, "a request whose overlay fails", |fakes| {
            let agent = fakes.agent().clone();
            let peer = &mut fakes.peer;
            let serial = get_secrets(peer, &agent, &Profile::new("missing"), &["password"], 1)?;
            keyring::search(peer, "missing", &[], Some(serial), &[])?;
            error_is(peer, serial, "UserCanceled")?;
            Ok(0)
        });
    }
}

type Step = fn(&mut Journey, &Service, usize, &Frame);

#[test]
fn network_secrets() {
    let options = Options {
        config: "output {\n scale = 1.15\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&NETWORK_SECRETS, options, |journey| {
        let bus = TestBus::start().expect("dbus-daemon for the private buses");
        let service = fakes(bus.address());
        let idle = journey.frame();
        let agent = launch(journey, &service, bus.address());
        quiet(journey, &service, &idle);
        stop(journey, agent);

        for step in [duplicate, cancelled, no_keyring, overlay_failure] as [Step; 4] {
            let agent = launch(journey, &service, bus.address());
            step(journey, &service, agent, &idle);
            stop(journey, agent);
            closed(journey, &idle);
        }
    });
}

stilra_journey::catalog!(NETWORK_SECRETS);
