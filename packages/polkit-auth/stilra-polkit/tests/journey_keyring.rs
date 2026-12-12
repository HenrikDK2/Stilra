//! The keyring system prompter (`stilra-polkit --keyring`) against gnome-keyring played by
//! `stilra_fakes::prompter` on a private session bus, with gcr's `sx-aes-1` exchange from
//! the independent `stilra_fakes::exchange`: strangers refused, the typed password sealed
//! back, Escape declining, a mismatched new password rejected in the open form, forged
//! signals ignored and malformed exchanges refused. Output scale 1.15, as in the Python case.

use std::io::Result;
use stilra_dbus::{Kind, Message, Value, testing::TestBus};
use stilra_fakes::bus::Peer;
use stilra_fakes::exchange::Exchange;
use stilra_fakes::prompter::{self, CALLBACK, NAME};
use stilra_journey::{
    Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect, frame, lockgreet,
    lockgreet::Worker,
};

const KEYRING_PROMPT: Meta = Meta {
    name: "keyring_prompt",
    risk: "The keyring prompter lets a caller that is not the keyring daemon prompt or stop \
           prompting, seals back anything but the typed password, answers anything but no \
           on Escape, accepts a new password that does not match its confirmation or hides \
           the mismatch, trusts a forged NameOwnerChanged, shows a prompt for a malformed \
           exchange, loses the native unlock prompt after a bus disconnect, or leaves its prompt on screen",
    doc: "docs/behavior/behavior-session.md#polkit-agent",
    paths: &[
        "packages/polkit-auth/stilra-polkit/src/keyring.rs",
        "packages/polkit-auth/stilra-polkit/src/keyring",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey keyring_prompt.py (case polkit)",
};

const WHOLE: Rect = [0, 0, 1280, 800];
const SECRETS: &str = "org.freedesktop.secrets";

/// gnome-keyring: the peer and its half of the exchange with the running prompter.
struct Keyring {
    peer: Peer,
    exchange: Exchange,
}

fn launch(
    journey: &mut Journey,
    address: &str,
    any_caller: bool,
    first: Option<TestBus>,
) -> (usize, Worker<Keyring>) {
    let endpoints = first
        .as_ref()
        .map(|bus| format!("{};{address}", bus.address()));
    let mut env = vec![
        (
            "DBUS_SESSION_BUS_ADDRESS",
            endpoints.as_deref().unwrap_or(address),
        ),
        ("WAYLAND_DEBUG", "client"),
    ];

    if any_caller {
        env.push(("STILRA_KEYRING_ANY_CALLER", "1"));
    }

    let prompter = journey.launch_env(env!("CARGO_BIN_EXE_stilra-polkit"), &["--keyring"], &env);
    if let Some(first) = first {
        // Lose the registered connection before unlock. The very same child must
        // claim the replacement bus and establish a new exchange there.
        let mut peer = Peer::connect(first.address()).unwrap();
        prompter::wait_owned(&mut peer, NAME).unwrap();
    }
    let keyring = Keyring {
        peer: Peer::connect(address).expect("connect the keyring"),
        exchange: Exchange::new().expect("the keyring's exchange key"),
    };

    let worker = Worker::start(keyring);
    worker.run(journey, "the prompter to own its name", |keyring| {
        prompter::wait_owned(&mut keyring.peer, NAME).map(|()| 0)
    });

    (prompter, worker)
}

fn stop(journey: &mut Journey, prompter: usize) {
    journey.app(prompter).terminate();
    assert!(
        journey.until_exit(prompter),
        "the prompter exits 0 on SIGTERM"
    );
}

fn error_name(peer: &mut Peer, serial: u32) -> Result<String> {
    Ok(peer.reply_to(serial)?.error_name.unwrap_or_default())
}

/// Without the fixture override the test process is no keyring daemon: refused and logged,
/// with or without the Secret Service name.
fn refuse_strangers(journey: &mut Journey, address: &str) {
    let (prompter, worker) = launch(journey, address, false, None);
    worker.run(journey, "strangers refused", |keyring| {
        let peer = &mut keyring.peer;
        // Some buses omit ProcessFD from credential replies if the recipient
        // didn't negotiate FDs. Probe delivery explicitly, even on those buses.
        let mut probe = Message::call(
            NAME,
            prompter::PATH,
            prompter::INTERFACE,
            "BeginPrompting",
            vec![Value::Fd(0)],
        );
        probe.fds.push(std::sync::Arc::new(
            std::fs::File::open("/dev/null")?.into(),
        ));
        let owner = prompter::owner_of(peer, NAME)?;
        let serial = peer.send(probe)?;
        let reply = peer.reply_to(serial)?;
        assert_eq!(
            reply.sender.as_deref(),
            Some(owner.as_str()),
            "the prompter must receive descriptor-bearing messages"
        );
        assert!(
            reply
                .error_name
                .is_some_and(|name| name.ends_with("AccessDenied"))
        );
        let denied = prompter::begin_prompting(peer, CALLBACK)?;
        assert!(error_name(peer, denied)?.ends_with("AccessDenied"));
        peer.claim(SECRETS)?;
        let again = prompter::begin_prompting(peer, CALLBACK)?;
        assert!(error_name(peer, again)?.ends_with("AccessDenied"));
        let stray = prompter::stop_prompting(peer, CALLBACK)?;
        assert!(error_name(peer, stray)?.ends_with("AccessDenied"));
        peer.release(SECRETS)?;
        Ok(0)
    });
    journey.until("the refusal to be logged", |journey| {
        journey
            .app(prompter)
            .log()
            .contains("rejected prompter caller")
    });
    stop(journey, prompter);
}

/// BeginPrompting answers with the prompter's public key, then performs one prompt.
fn begin(journey: &mut Journey, worker: &Worker<Keyring>, new: bool) {
    worker.run(journey, "the prompter key, then a prompt", move |keyring| {
        let peer = &mut keyring.peer;
        prompter::begin_prompting(peer, CALLBACK)?;
        let first = prompter::ready(peer)?;
        assert_eq!(first.reply, "");
        assert!(
            first.exchange.starts_with("[sx-aes-1]\npublic="),
            "{first:?}"
        );
        assert_eq!(keyring.exchange.receive(&first.exchange)?, None);
        let public = keyring.exchange.public();
        prompter::perform(&mut keyring.peer, CALLBACK, new, &public)?;
        Ok(0)
    });
}

/// The prompt as one horizontally centred card holding the keyboard.
fn shown(journey: &mut Journey, prompter: usize, idle: &Frame) -> (Frame, Rect) {
    journey.until("the prompt to take the keyboard", |journey| {
        lockgreet::keyboard_entered(journey.app(prompter))
    });
    let shown = journey.until_frame("the prompt to show", |frame| {
        frame::max_difference(frame, idle, WHOLE) > 20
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
        frame::max_difference(frame, idle, WHOLE) <= 2
    });
}

/// The answer to the performed prompt and the secret it sealed, if any.
fn answer(
    journey: &mut Journey,
    worker: &Worker<Keyring>,
    reply: &'static str,
    secret: &'static [u8],
) {
    worker.run(journey, "the prompt's answer", move |keyring| {
        let ready = prompter::ready(&mut keyring.peer)?;
        assert_eq!(ready.reply, reply);
        let sealed = keyring.exchange.receive(&ready.exchange)?;
        assert_eq!(sealed.as_deref(), (!secret.is_empty()).then_some(secret));
        Ok(0)
    });
}

/// The typed password comes back sealed with the exchange key; then, without a prompt, a
/// forged NameOwnerChanged is ignored, a malformed exchange is refused, and prompting stops.
fn unlock(journey: &mut Journey, address: &str, idle: &Frame) {
    let (prompter, worker) = launch(journey, address, true, Some(TestBus::start().unwrap()));
    begin(journey, &worker, false);
    shown(journey, prompter, idle);
    journey.text("correct horse");
    journey.key("Return");
    answer(journey, &worker, "yes", b"correct horse");

    worker.run(
        journey,
        "forged signal, malformed exchange, stop",
        |keyring| {
            let peer = &mut keyring.peer;
            let fresh = format!("{CALLBACK}2");
            prompter::begin_prompting(peer, &fresh)?;
            prompter::ready(peer)?;
            let owner = prompter::owner_of(peer, NAME)?;
            prompter::forge_owner_changed(peer, &owner)?;
            let broken = prompter::perform(peer, &fresh, false, "[sx-aes-1]\npublic=AA==\n")?;
            let error = peer.reply_to(broken)?;
            assert_eq!(error.kind, Kind::Error);
            assert!(
                error
                    .error_name
                    .unwrap_or_default()
                    .ends_with("InvalidArgs")
            );
            let stop = prompter::stop_prompting(peer, CALLBACK)?;
            assert_eq!(peer.reply_to(stop)?.kind, Kind::Return);
            Ok(0)
        },
    );
    closed(journey, idle);
    stop(journey, prompter);
}

/// Escape declines without a secret.
fn cancel(journey: &mut Journey, address: &str, idle: &Frame) {
    let (prompter, worker) = launch(journey, address, true, None);
    begin(journey, &worker, false);
    shown(journey, prompter, idle);
    journey.key("Escape");
    answer(journey, &worker, "no", b"");
    closed(journey, idle);
    stop(journey, prompter);
}

/// Error-notice red (keyring_prompt.py `has_notice`).
fn notice(frame: &Frame, card: Rect) -> usize {
    frame
        .pixels(card)
        .filter(|&(_, _, [r, g, b])| r > 200 && g < 120 && b < 120)
        .count()
}

/// A new password and a different confirmation keep the form open with a red notice;
/// Escape then declines without a secret.
fn mismatch(journey: &mut Journey, address: &str, idle: &Frame) {
    let (prompter, worker) = launch(journey, address, true, None);
    begin(journey, &worker, true);
    let (before, card) = shown(journey, prompter, idle);
    assert_eq!(notice(&before, card), 0, "no notice before submitting");
    journey.text("first password");
    journey.key("Tab");
    journey.text("other password");
    journey.key("Return");
    journey.until_frame("the mismatch notice in the open form", |frame| {
        notice(frame, card) > 20
    });
    journey.key("Escape");
    answer(journey, &worker, "no", b"");
    closed(journey, idle);
    stop(journey, prompter);
}

#[test]
fn keyring_prompt() {
    let options = Options {
        config: "output {\n scale = 1.15\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&KEYRING_PROMPT, options, |journey| {
        let bus = TestBus::start().expect("dbus-daemon for the private session bus");
        let idle = journey.frame();
        // The prompter connects to the compositor per prompt and the fixture's
        // WAYLAND_SOCKET serves one connection: one prompter per prompt.
        refuse_strangers(journey, bus.address());
        unlock(journey, bus.address(), &idle);
        cancel(journey, bus.address(), &idle);
        mismatch(journey, bus.address(), &idle);
    });
}

stilra_journey::catalog!(KEYRING_PROMPT);
