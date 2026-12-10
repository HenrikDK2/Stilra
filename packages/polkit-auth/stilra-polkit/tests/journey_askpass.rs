//! `stilra-ssh-askpass` against the in-process compositor: the detached OpenSSH credential
//! and confirmation prompts answer on stdout only when submitted, and leave nothing behind.

use stilra_journey::{Clock, Control, Journey, Meta, Options, frame, lockgreet};

const SSH_ASKPASS: Meta = Meta {
    name: "ssh_askpass",
    risk: "The SSH askpass prompt does not show, answers a passphrase or password other \
           than the typed one, confirms an unknown host or key use without the user \
           choosing Confirm, answers after Escape, or leaves its dialog on screen",
    doc: "docs/behavior/behavior-session.md#polkit-agent",
    paths: &["packages/polkit-auth/stilra-polkit/src/bin/stilra-ssh-askpass.rs"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/polkit_cases.py ssh_askpass (case polkit)",
};

const WHOLE: [i32; 4] = [0, 0, 1280, 800];

struct Prompt {
    text: &'static str,
    hint: &'static str,
    typed: bool,
    keys: &'static [&'static str],
    /// The stdout line of a submitted answer; `None`: exit 1 and print nothing.
    answer: Option<&'static str>,
}

const PROMPTS: [Prompt; 5] = [
    Prompt {
        text: "Enter passphrase for key 'fixture':",
        hint: "",
        typed: true,
        keys: &["Return"],
        answer: Some("fixture"),
    },
    Prompt {
        text: "fixture@host's password:",
        hint: "",
        typed: true,
        keys: &["Return"],
        answer: Some("fixture"),
    },
    // Confirmation prompts focus Cancel first: Tab reaches Confirm.
    Prompt {
        text: "Are you sure you want to continue connecting (yes/no)?",
        hint: "",
        typed: false,
        keys: &["Tab", "Return"],
        answer: Some("yes"),
    },
    Prompt {
        text: "Allow key use?",
        hint: "confirm",
        typed: false,
        keys: &["Return"],
        answer: None,
    },
    Prompt {
        text: "Password:",
        hint: "",
        typed: true,
        keys: &["Escape"],
        answer: None,
    },
];

fn ask(journey: &mut Journey, idle: &frame::Frame, prompt: &Prompt) {
    let askpass = journey.launch_env(
        env!("CARGO_BIN_EXE_stilra-ssh-askpass"),
        &[prompt.text],
        &[
            ("SSH_ASKPASS_PROMPT", prompt.hint),
            ("WAYLAND_DEBUG", "client"),
        ],
    );
    journey.until("the askpass prompt to take the keyboard", |journey| {
        lockgreet::keyboard_entered(journey.app(askpass))
    });
    journey.until_frame("the askpass prompt to show", |frame| {
        frame::max_difference(frame, idle, WHOLE) > 20
    });

    if prompt.typed {
        journey.text("fixture");
    }

    for key in prompt.keys {
        journey.key(key);
    }

    let success = journey.until_exit(askpass);
    let app = journey.app(askpass);
    let printed = ["fixture", "yes"].map(|line| lockgreet::printed(app, line));

    match prompt.answer {
        Some(answer) => {
            assert!(success, "{:?}: submitted answers exit 0", prompt.text);
            let expected = [
                usize::from(answer == "fixture"),
                usize::from(answer == "yes"),
            ];
            assert_eq!(
                printed, expected,
                "{:?} answers {answer:?} once",
                prompt.text
            );
        }
        None => {
            assert!(!success, "{:?}: no answer exits 1", prompt.text);
            assert_eq!(printed, [0, 0], "{:?} prints nothing", prompt.text);
        }
    }

    journey.until_frame("the askpass prompt to close", |frame| {
        frame::max_difference(frame, idle, WHOLE) <= 2
    });
}

#[test]
fn ssh_askpass() {
    stilra_journey::run(&SSH_ASKPASS, Options::default(), |journey| {
        let idle = journey.frame();

        for prompt in &PROMPTS {
            ask(journey, &idle, prompt);
        }
    });
}

stilra_journey::catalog!(SSH_ASKPASS);
