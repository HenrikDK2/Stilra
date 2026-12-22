//! PAM messages that ask nothing: the greeter answers them itself and keeps their text
//! up, also for a moment when the sign-in has already succeeded.

use crate::journey_greeter::{focused, launch, sessions};
use std::sync::mpsc::{self, Receiver, Sender};
use stilra_fakes::greetd::{Greetd, Reply};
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

/// Plays greetd: each request is reported and then waits for the journey's reply.
struct Greeting {
    requests: Receiver<Option<Option<String>>>,
    replies: Sender<Reply>,
    sent: Receiver<()>,
}

impl Greeting {
    fn serve(path: &std::path::Path) -> Self {
        let greetd = Greetd::bind(path).expect("bind the private greetd socket");
        let (replies, next) = mpsc::channel::<Reply>();
        let (requested, requests) = mpsc::channel();
        let (delivered, sent) = mpsc::channel();

        std::thread::spawn(move || {
            let mut conversation = greetd.accept().expect("the greeter connects");
            while let Ok(request) = conversation.read() {
                let _ = requested.send(request.response);
                let Ok(reply) = next.recv() else { return };
                conversation.send(&reply).expect("reply to the greeter");
                let _ = delivered.send(());
            }
        });

        Self {
            requests,
            replies,
            sent,
        }
    }

    /// Returns once the reply is in the greeter's socket: only then does the harness see the
    /// greeter work on it and wait for that.
    fn reply(&self, reply: Reply) {
        self.replies.send(reply).unwrap();
        self.sent.recv().unwrap();
    }

    fn request(&self, journey: &mut Journey, what: &str) -> Option<Option<String>> {
        let mut request = None;
        journey.until(what, |_| {
            request = self.requests.try_recv().ok();
            request.is_some()
        });
        request.unwrap()
    }

    /// The greeter's next request, which must come without any time passing.
    fn at_once(&self, journey: &mut Journey, what: &str) {
        let came = journey.until_still(600, |_| self.requests.try_recv().is_ok());
        assert!(came, "{what} waited");
    }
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
        let greetd = Greeting::serve(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });
        let idle = journey.frame();
        journey.key("Return");
        assert_eq!(greetd.request(journey, "the session request"), None);
        let busy = note_changes(journey, &idle, "the busy text");

        // No key is pressed: PAM looks at the security key only after this answer.
        greetd.reply(Reply::AuthMessage("info", "Touch your security key".into()));
        let answer = greetd.request(journey, "the answer to the message");
        assert_eq!(answer, Some(None));
        let touch = note_changes(journey, &busy, "the message to stay while PAM waits");
        journey.shot_frame("touch", &touch);

        greetd.reply(Reply::AuthMessage("error", "No key was found".into()));
        let answer = greetd.request(journey, "the answer to the error");
        assert_eq!(answer, Some(None));
        let error = note_changes(journey, &touch, "the error");

        greetd.reply(Reply::password_prompt());
        journey.until_frame("the error to stay with the password prompt", |now| {
            frame::max_difference(now, &error, [300, 300, 200, 40]) > 10
                && frame::max_difference(now, &idle, NOTE) > 60
        });
        journey.shot("prompt");
        journey.text("test");
        journey.key("Return");
        let answer = greetd.request(journey, "the password");
        assert_eq!(answer, Some(Some("test".into())));
        greetd.reply(Reply::Success);
        greetd.request(journey, "the session to start");
        greetd.reply(Reply::Success);
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

/// Frames of one second at the harness default of 120 Hz.
const SECOND: u32 = 120;

/// Signs in until PAM's message shows; the reply that ends the sign-in is still to come.
fn warned(journey: &mut Journey, greetd: &Greeting) -> Frame {
    journey.settle();
    journey.key("Return");
    greetd.request(journey, "the session request");
    journey.settle();
    let busy = journey.frame();
    let text = "Your password will expire in 3 days";
    greetd.reply(Reply::AuthMessage("info", text.into()));
    greetd.request(journey, "the answer to the message");
    note_changes(journey, &busy, "the warning")
}

/// Refuses to start the session, which brings the sign-in back.
fn refuse(journey: &mut Journey, greetd: &Greeting) {
    greetd.reply(Reply::Error("error", "No".into()));
    greetd.request(journey, "the cancellation");
    greetd.reply(Reply::Success);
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
        let greetd = Greeting::serve(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });

        journey.step("a warning just before success stays up to be read");
        let warning = warned(journey, &greetd);
        greetd.reply(Reply::Success);
        journey.frames(SECOND);
        assert!(
            greetd.requests.try_recv().is_err(),
            "the warning flashed by"
        );
        let read = journey.frame();
        journey.shot_frame("warning", &read);
        assert_eq!(frame::max_difference(&read, &warning, NOTE), 0);
        journey.frames(SECOND);
        greetd.at_once(journey, "the session after the warning");
        refuse(journey, &greetd);

        journey.step("Enter ends the wait");
        warned(journey, &greetd);
        greetd.reply(Reply::Success);
        journey.settle();
        assert!(
            greetd.requests.try_recv().is_err(),
            "the warning flashed by"
        );
        journey.key("Return");
        greetd.at_once(journey, "the session after Enter");
        refuse(journey, &greetd);

        journey.step("a message that has been up adds no wait");
        warned(journey, &greetd);
        journey.frames(2 * SECOND);
        greetd.reply(Reply::Success);
        greetd.at_once(journey, "the session after an old message");
        refuse(journey, &greetd);

        journey.step("a sign-in without messages starts at once");
        journey.settle();
        journey.key("Return");
        greetd.request(journey, "the session request");
        greetd.reply(Reply::Success);
        greetd.at_once(journey, "the session");
        greetd.reply(Reply::Success);
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

stilra_journey::catalog!(GREETER_MESSAGES);
