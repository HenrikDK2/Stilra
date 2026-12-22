//! PAM messages that ask nothing: the greeter answers them itself and keeps their text
//! up, also for a moment when the sign-in has already succeeded.

use crate::journey_greeter::{focused, launch, sessions};
use std::sync::mpsc::{self, Receiver};
use stilra_fakes::greetd::{Conversation, Greetd, Reply};
use stilra_journey::{Frame, Journey, Meta, Options, frame};

const GREETER_MESSAGES: Meta = Meta {
    name: "greeter_messages",
    risk: "the login screen looks frozen while PAM waits for a security key: it waits for \
           Enter on a message, or hides its text; a warning before the session flashes by",
    doc: "docs/usage/greeter.md#greeter",
    paths: &["packages/stilra-greeter/main/src", "libs/services/greetd"],
    ..Meta::DEFAULT
};

/// The line under the password field.
const NOTE: frame::Rect = [240, 340, 320, 60];

/// Plays greetd: a thread reports the requests, and the journey answers them.
struct PlayedGreetd {
    connected: Receiver<Conversation>,
    conversation: Option<Conversation>,
    requests: Receiver<Option<Option<String>>>,
}

impl PlayedGreetd {
    fn listen(path: &std::path::Path) -> Self {
        let greetd = Greetd::bind(path).expect("bind the private greetd socket");
        let (connect, connected) = mpsc::channel();
        let (report, requests) = mpsc::channel();

        std::thread::spawn(move || {
            let mut conversation = greetd.accept().expect("the greeter connects");
            let answers = conversation.try_clone().expect("a handle for the answers");
            let _ = connect.send(answers);
            while let Ok(request) = conversation.read() {
                let _ = report.send(request.response);
            }
        });

        Self {
            connected,
            conversation: None,
            requests,
        }
    }

    /// Answers a request already received. The reply is in the greeter's socket on return:
    /// handed to another thread, it could come after the journey has seen the greeter settle.
    fn reply(&mut self, reply: &Reply) {
        self.conversation
            .get_or_insert_with(|| self.connected.recv().expect("the greeter connected"))
            .send(reply)
            .expect("reply to the greeter");
    }

    fn requested(&self) -> bool {
        self.requests.try_recv().is_ok()
    }
}

fn request(journey: &mut Journey, greetd: &PlayedGreetd, what: &str) -> Option<Option<String>> {
    let mut request = None;
    journey.until(what, |_| {
        request = greetd.requests.try_recv().ok();
        request.is_some()
    });
    request.unwrap()
}

fn note_changes(journey: &mut Journey, before: &Frame, what: &str) -> Frame {
    journey.until_frame(what, |now| frame::max_difference(now, before, NOTE) > 60)
}

#[test]
fn greeter_messages() {
    let options = Options {
        size: (800, 600),
        ..Options::default()
    };

    stilra_journey::run(&GREETER_MESSAGES, options, |journey| {
        let root = journey.root().to_owned();
        let share = sessions(&root);
        let mut greetd = PlayedGreetd::listen(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });
        let idle = journey.frame();
        journey.key("Return");
        assert_eq!(request(journey, &greetd, "the session request"), None);
        let busy = note_changes(journey, &idle, "the busy text");

        // No key is pressed: PAM looks at the security key only after this answer.
        greetd.reply(&Reply::AuthMessage(
            "info",
            "Touch your security key".into(),
        ));
        let answer = request(journey, &greetd, "the answer to the message");
        assert_eq!(answer, Some(None));
        let touch = note_changes(journey, &busy, "the message to stay while PAM waits");
        journey.shot_frame("touch", &touch);

        greetd.reply(&Reply::AuthMessage("error", "No key was found".into()));
        let answer = request(journey, &greetd, "the answer to the error");
        assert_eq!(answer, Some(None));
        let error = note_changes(journey, &touch, "the error");

        greetd.reply(&Reply::password_prompt());
        journey.until_frame("the error to stay with the password prompt", |now| {
            frame::max_difference(now, &error, [300, 300, 200, 40]) > 10
                && frame::max_difference(now, &idle, NOTE) > 60
        });
        journey.shot("prompt");
        journey.text("test");
        journey.key("Return");
        let answer = request(journey, &greetd, "the password");
        assert_eq!(answer, Some(Some("test".into())));
        greetd.reply(&Reply::Success);
        request(journey, &greetd, "the session to start");
        greetd.reply(&Reply::Success);
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

/// Frames of one second at the harness default of 120 Hz.
const SECOND: u32 = 120;

/// The greeter's next request, which must come without any time passing.
fn at_once(journey: &mut Journey, greetd: &PlayedGreetd, what: &str) {
    let came = journey.until_still(600, |_| greetd.requested());
    assert!(came, "{what} waited");
}

/// Signs in until PAM's message shows; the reply that ends the sign-in is still to come.
fn warned(journey: &mut Journey, greetd: &mut PlayedGreetd) -> Frame {
    journey.settle();
    journey.key("Return");
    request(journey, greetd, "the session request");
    journey.settle();
    let busy = journey.frame();
    let text = "Your password will expire in 3 days";
    greetd.reply(&Reply::AuthMessage("info", text.into()));
    request(journey, greetd, "the answer to the message");
    note_changes(journey, &busy, "the warning")
}

/// Refuses to start the session, which brings the sign-in back.
fn refuse(journey: &mut Journey, greetd: &mut PlayedGreetd) {
    greetd.reply(&Reply::Error("error", "No".into()));
    request(journey, greetd, "the cancellation");
    greetd.reply(&Reply::Success);
}

#[test]
fn greeter_message_before_success() {
    let options = Options {
        size: (800, 600),
        ..Options::default()
    };

    stilra_journey::run(&GREETER_MESSAGES, options, |journey| {
        let root = journey.root().to_owned();
        let share = sessions(&root);
        let mut greetd = PlayedGreetd::listen(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });

        journey.step("a warning just before success stays up to be read");
        let warning = warned(journey, &mut greetd);
        greetd.reply(&Reply::Success);
        journey.frames(SECOND);
        assert!(!greetd.requested(), "the warning flashed by");
        let read = journey.frame();
        journey.shot_frame("warning", &read);
        assert_eq!(frame::max_difference(&read, &warning, NOTE), 0);
        journey.frames(SECOND);
        at_once(journey, &greetd, "the session after the warning");
        refuse(journey, &mut greetd);

        journey.step("Enter ends the wait");
        warned(journey, &mut greetd);
        greetd.reply(&Reply::Success);
        journey.settle();
        assert!(!greetd.requested(), "the warning flashed by");
        journey.key("Return");
        at_once(journey, &greetd, "the session after Enter");
        refuse(journey, &mut greetd);

        journey.step("a message that has been up adds no wait");
        warned(journey, &mut greetd);
        journey.frames(2 * SECOND);
        greetd.reply(&Reply::Success);
        at_once(journey, &greetd, "the session after an old message");
        refuse(journey, &mut greetd);

        journey.step("a sign-in without messages starts at once");
        journey.settle();
        journey.key("Return");
        request(journey, &greetd, "the session request");
        greetd.reply(&Reply::Success);
        at_once(journey, &greetd, "the session");
        greetd.reply(&Reply::Success);
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

#[test]
fn greeter_message_before_password() {
    let options = Options {
        size: (800, 600),
        ..Options::default()
    };

    stilra_journey::run(&GREETER_MESSAGES, options, |journey| {
        let root = journey.root().to_owned();
        let share = sessions(&root);
        let (reply, received) = greetd(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });
        journey.text("test");
        journey.key("Return");
        request(journey, &received, "the session request");

        for text in ["Touch your security key", "No key was found"] {
            reply.send(Reply::AuthMessage("info", text.into())).unwrap();
            let answer = request(journey, &received, "the answer to the message");
            assert_eq!(answer, Some(None));
        }

        journey.step("the password typed before the messages answers the prompt");
        reply.send(Reply::password_prompt()).unwrap();
        let answer = request(journey, &received, "the password typed at the start");
        assert_eq!(answer, Some(Some("test".into())));

        journey.step("a second password prompt waits for the user");
        reply.send(Reply::password_prompt()).unwrap();
        let again = journey.until_still(SECOND, |_| received.try_recv().is_ok());
        assert!(!again, "the used password was sent again");
        journey.text("new");
        journey.key("Return");
        let answer = request(journey, &received, "the second password");
        assert_eq!(answer, Some(Some("new".into())));
        reply.send(Reply::Success).unwrap();
        request(journey, &received, "the session to start");
        reply.send(Reply::Success).unwrap();
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

stilra_journey::catalog!(GREETER_MESSAGES);
