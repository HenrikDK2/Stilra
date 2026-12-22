use super::*;
use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::Path,
    process,
    sync::mpsc::{self, Receiver},
    thread,
};
use stilra_fakes::{
    bus::TIMEOUT,
    greetd::{Conversation, Greetd, Reply as PeerReply},
};

// GREETD_SOCK and dumpability belong to the whole process. Each child runs one test with
// only its private socket available, without changing the parent test environment.
fn isolated(name: &str) -> bool {
    if env::var("STILRA_GREETER_AUTH_TEST").as_deref() == Ok(name) {
        return false;
    }

    let root = env::temp_dir().join(format!("stilra-greeter-{}-{name}", process::id()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let status = process::Command::new(env::current_exe().unwrap())
        .env_clear()
        .env("STILRA_GREETER_AUTH_TEST", name)
        .env("GREETD_SOCK", "greetd")
        .env("XDG_DATA_DIRS", "/dev/null")
        .env("WAYLAND_DISPLAY", "/dev/null")
        .current_dir(&root)
        .arg("--exact")
        .arg(format!("auth::tests::{name}"))
        .arg("--nocapture")
        .status();
    fs::remove_dir_all(root).unwrap();
    assert!(status.unwrap().success());
    true
}

fn connection() -> (Greetd, Client, Conversation) {
    let server = Greetd::bind(Path::new("greetd")).unwrap();
    let client = Client::connect().unwrap();
    let peer = server.accept().unwrap();
    (server, client, peer)
}

fn create() -> Request {
    Request::Create {
        user: "fixture".into(),
        password: None,
    }
}

fn run(request: Request, client: Option<Client>) -> Receiver<Result> {
    let (completed, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = completed.send(request.run(client));
    });
    result
}

fn assert_failed(result: &Result, text: &str) {
    assert!(matches!(&result.outcome, Outcome::Failed(actual) if actual == text));
}

#[test]
fn cleanup_disconnect_preserves_denial_and_reconnects() {
    if isolated("cleanup_disconnect_preserves_denial_and_reconnects") {
        return;
    }
    let (server, client, mut peer) = connection();
    let worker = run(create(), Some(client));
    peer.exchange("create_session", &PeerReply::wrong_password())
        .unwrap();
    assert_eq!(peer.read().unwrap().kind, "cancel_session");
    drop(peer);
    let result = worker.recv_timeout(TIMEOUT).unwrap();
    assert_failed(&result, "Sign-in failed: Wrong password");
    assert!(result.client.is_none());

    let (accepted, incoming) = mpsc::channel();
    thread::spawn(move || {
        let _ = accepted.send(server.accept());
    });
    let retry = run(create(), result.client);
    let mut peer = incoming.recv_timeout(TIMEOUT).unwrap().unwrap();
    peer.exchange("create_session", &PeerReply::Success)
        .unwrap();
    let result = retry.recv_timeout(TIMEOUT).unwrap();
    assert!(matches!(result.outcome, Outcome::Ready));
    assert!(result.client.is_some());
}

#[test]
fn cleanup_success_preserves_connection_for_retry() {
    if isolated("cleanup_success_preserves_connection_for_retry") {
        return;
    }
    let (_server, client, mut peer) = connection();
    let worker = run(create(), Some(client));
    peer.exchange("create_session", &PeerReply::wrong_password())
        .unwrap();
    peer.exchange("cancel_session", &PeerReply::Success)
        .unwrap();
    let result = worker.recv_timeout(TIMEOUT).unwrap();
    assert_failed(&result, "Sign-in failed: Wrong password");
    assert!(result.client.is_some());

    let retry = run(create(), result.client);
    peer.exchange("create_session", &PeerReply::Success)
        .unwrap();
    let result = retry.recv_timeout(TIMEOUT).unwrap();
    assert!(matches!(result.outcome, Outcome::Ready));
    assert!(result.client.is_some());
}

#[test]
fn cleanup_rejection_preserves_start_error_and_discards_client() {
    if isolated("cleanup_rejection_preserves_start_error_and_discards_client") {
        return;
    }
    let (_server, client, mut peer) = connection();
    let worker = run(
        Request::Start {
            command: vec!["fixture-session".into()],
            desktop: "fixture".into(),
        },
        Some(client),
    );
    peer.exchange(
        "start_session",
        &PeerReply::Error("error", "Session refused".into()),
    )
    .unwrap();
    peer.exchange(
        "cancel_session",
        &PeerReply::Error("error", "Cancellation refused".into()),
    )
    .unwrap();
    let result = worker.recv_timeout(TIMEOUT).unwrap();
    assert_failed(&result, "Session refused");
    assert!(result.client.is_none());
}

#[test]
fn explicit_cancellation_success_preserves_connection() {
    if isolated("explicit_cancellation_success_preserves_connection") {
        return;
    }
    let (_server, client, mut peer) = connection();
    let worker = run(Request::Cancel, Some(client));
    peer.exchange("cancel_session", &PeerReply::Success)
        .unwrap();
    let result = worker.recv_timeout(TIMEOUT).unwrap();
    assert!(matches!(result.outcome, Outcome::Cancelled));
    assert!(result.client.is_some());
}

#[test]
fn explicit_cancellation_rejection_discards_client() {
    if isolated("explicit_cancellation_rejection_discards_client") {
        return;
    }
    let (_server, client, mut peer) = connection();
    let worker = run(Request::Cancel, Some(client));
    peer.exchange(
        "cancel_session",
        &PeerReply::Error("error", "Cancellation refused".into()),
    )
    .unwrap();
    let result = worker.recv_timeout(TIMEOUT).unwrap();
    assert_failed(&result, "Cancellation refused");
    assert!(result.client.is_none());
}

#[test]
fn start_acceptance_keeps_the_private_signal_out_of_greetd() {
    if isolated("start_acceptance_keeps_the_private_signal_out_of_greetd") {
        return;
    }
    let (_server, client, mut peer) = connection();
    let worker = run(
        Request::Start {
            command: vec!["stilra-session".into()],
            desktop: "wm".into(),
        },
        Some(client),
    );
    let request = peer.exchange("start_session", &PeerReply::Success).unwrap();
    assert_eq!(request.cmd, ["stilra-session"]);
    assert_eq!(
        request.env,
        ["XDG_SESSION_TYPE=wayland", "XDG_CURRENT_DESKTOP=wm"]
    );
    let result = worker.recv_timeout(TIMEOUT).unwrap();
    assert!(matches!(result.outcome, Outcome::Started));
}

#[test]
fn dump_protection_precedes_input_and_covers_authentication() {
    use stilra_sys::secret::dumps_disabled;

    if isolated("dump_protection_precedes_input_and_covers_authentication") {
        return;
    }
    assert!(crate::run().is_err());
    assert!(dumps_disabled().unwrap());
    thread::spawn(|| {
        let mut password = Credential::field(32);
        password.insert('x');
        assert!(dumps_disabled().unwrap());
        let request = Request::Create {
            user: "fixture".into(),
            password: Some(password),
        };
        assert!(matches!(request.run(None).outcome, Outcome::Failed(_)));
        assert!(dumps_disabled().unwrap());
    })
    .join()
    .unwrap();
}
