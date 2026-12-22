//! PAM messages that ask nothing: the greeter answers them itself and keeps their text up.

use crate::journey_greeter::{focused, launch, sessions};
use std::sync::mpsc::{self, Receiver, Sender};
use stilra_fakes::greetd::{Greetd, Reply};
use stilra_journey::{Frame, Journey, Meta, Options, frame};

const GREETER_MESSAGES: Meta = Meta {
    name: "greeter_messages",
    risk: "the login screen looks frozen while PAM waits for a security key: it waits for \
           Enter on a message, or hides its text",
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

stilra_journey::catalog!(GREETER_MESSAGES);
