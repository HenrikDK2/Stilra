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

/// Plays greetd: each reply waits for the journey, and each request is reported.
fn greetd(path: &std::path::Path) -> (Sender<Reply>, Receiver<Option<Option<String>>>) {
    let greetd = Greetd::bind(path).expect("bind the private greetd socket");
    let (replies, next) = mpsc::channel::<Reply>();
    let (requests, received) = mpsc::channel();

    std::thread::spawn(move || {
        let mut conversation = greetd.accept().expect("the greeter connects");
        while let Ok(request) = conversation.read() {
            let _ = requests.send(request.response);
            let Ok(reply) = next.recv() else { return };
            conversation.send(&reply).expect("reply to the greeter");
        }
    });

    (replies, received)
}

fn request(
    journey: &mut Journey,
    received: &Receiver<Option<Option<String>>>,
    what: &str,
) -> Option<Option<String>> {
    let mut request = None;
    journey.until(what, |_| {
        request = received.try_recv().ok();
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
        let (reply, received) = greetd(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });
        let idle = journey.frame();
        journey.key("Return");
        assert_eq!(request(journey, &received, "the session request"), None);
        let busy = note_changes(journey, &idle, "the busy text");

        // No key is pressed: PAM looks at the security key only after this answer.
        reply
            .send(Reply::AuthMessage("info", "Touch your security key".into()))
            .unwrap();
        let answer = request(journey, &received, "the answer to the message");
        assert_eq!(answer, Some(None));
        let touch = note_changes(journey, &busy, "the message to stay while PAM waits");
        journey.shot_frame("touch", &touch);

        reply
            .send(Reply::AuthMessage("error", "No key was found".into()))
            .unwrap();
        let answer = request(journey, &received, "the answer to the error");
        assert_eq!(answer, Some(None));
        let error = note_changes(journey, &touch, "the error");

        reply.send(Reply::password_prompt()).unwrap();
        journey.until_frame("the error to stay with the password prompt", |now| {
            frame::max_difference(now, &error, [300, 300, 200, 40]) > 10
                && frame::max_difference(now, &idle, NOTE) > 60
        });
        journey.shot("prompt");
        journey.text("test");
        journey.key("Return");
        let answer = request(journey, &received, "the password");
        assert_eq!(answer, Some(Some("test".into())));
        reply.send(Reply::Success).unwrap();
        request(journey, &received, "the session to start");
        reply.send(Reply::Success).unwrap();
        assert!(journey.until_exit(greeter), "the greeter exits");
    });
}

/// Frames of one second at the harness default of 120 Hz.
const SECOND: u32 = 120;

/// The greeter's next request, which must come without any time passing.
fn at_once(journey: &mut Journey, received: &Receiver<Option<Option<String>>>, what: &str) {
    let came = journey.until_still(600, |_| received.try_recv().is_ok());
    assert!(came, "{what} waited");
}

/// Signs in until PAM's message shows; the reply that ends the sign-in is still to come.
fn warned(
    journey: &mut Journey,
    reply: &Sender<Reply>,
    received: &Receiver<Option<Option<String>>>,
) -> Frame {
    journey.settle();
    journey.key("Return");
    request(journey, received, "the session request");
    journey.settle();
    let busy = journey.frame();
    let text = "Your password will expire in 3 days";
    reply.send(Reply::AuthMessage("info", text.into())).unwrap();
    request(journey, received, "the answer to the message");
    note_changes(journey, &busy, "the warning")
}

/// Refuses to start the session, which brings the sign-in back.
fn refuse(
    journey: &mut Journey,
    reply: &Sender<Reply>,
    received: &Receiver<Option<Option<String>>>,
) {
    reply.send(Reply::Error("error", "No".into())).unwrap();
    request(journey, received, "the cancellation");
    reply.send(Reply::Success).unwrap();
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
        let (reply, received) = greetd(&root.join("greetd"));
        let greeter = launch(journey, &share);
        journey.until("keyboard focus on the greeter", |journey| {
            focused(journey.app(greeter))
        });

        journey.step("a warning just before success stays up to be read");
        let warning = warned(journey, &reply, &received);
        reply.send(Reply::Success).unwrap();
        journey.frames(SECOND);
        assert!(received.try_recv().is_err(), "the warning flashed by");
        let read = journey.frame();
        journey.shot_frame("warning", &read);
        assert_eq!(frame::max_difference(&read, &warning, NOTE), 0);
        journey.frames(SECOND);
        at_once(journey, &received, "the session after the warning");
        refuse(journey, &reply, &received);

        journey.step("Enter ends the wait");
        warned(journey, &reply, &received);
        reply.send(Reply::Success).unwrap();
        journey.settle();
        assert!(received.try_recv().is_err(), "the warning flashed by");
        journey.key("Return");
        at_once(journey, &received, "the session after Enter");
        refuse(journey, &reply, &received);

        journey.step("a message that has been up adds no wait");
        warned(journey, &reply, &received);
        journey.frames(2 * SECOND);
        reply.send(Reply::Success).unwrap();
        at_once(journey, &received, "the session after an old message");
        refuse(journey, &reply, &received);

        journey.step("a sign-in without messages starts at once");
        journey.settle();
        journey.key("Return");
        request(journey, &received, "the session request");
        reply.send(Reply::Success).unwrap();
        at_once(journey, &received, "the session");
        reply.send(Reply::Success).unwrap();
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
