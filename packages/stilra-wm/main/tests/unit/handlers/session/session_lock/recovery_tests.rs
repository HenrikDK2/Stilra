//! Private clients only. The child never exchanges Wayland requests: the server
//! fixture creates its resources and exercises the normal ownership transitions.
use std::{
    io::{Read, Write},
    os::{
        fd::OwnedFd,
        unix::{
            net::{UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    process::Command,
    sync::Arc,
};
use stilra_sys::time::monotonic_ns;
use stilra_test::{HANG_TIMEOUT, KillOnDrop, Sandbox, Watchdog};
use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1 as lock;
use wayland_server::DisplayHandle;
use wm::testing::internals::handlers::session::session_lock::recovery::SessionLockRecoveryState as _;
use wm::testing::internals::handlers::session::session_lock::{take_lock, unlock_from};
use wm::testing::internals::user_data::Data;
use wm_capture_ops::policy::Origin;
use wm_gpu_frame::direct::DirectState;
use wm_links::contracts::SessionLockPresentedState as _;
use wm_render::animation::session::AnimationSessionState as _;
use wm_state::State;

#[stilra_unit::test]
fn isolated_socket_peer() {
    let Some(path) = std::env::var_os("ISOLATED_PEER_PATH") else {
        return;
    };
    let mut socket = UnixStream::connect(path).unwrap();
    let mut byte = [0];
    socket.read_exact(&mut byte).unwrap();
    if byte == [1] {
        let input = OwnedFd::from(socket.try_clone().unwrap());
        let error = Command::new("/bin/sh")
            .args(["-c", "printf R; read -r line"])
            .stdin(input)
            .stdout(OwnedFd::from(socket))
            .exec();
        panic!("exec failed: {error}");
    }
    socket.write_all(b"R").unwrap();
    let _ = socket.read(&mut byte);
}

fn public(
    handle: &mut DisplayHandle,
    socket: UnixStream,
    origin: Origin,
) -> lock::ExtSessionLockV1 {
    let client = handle.insert_client(socket, Arc::new(origin)).unwrap();
    client
        .create_resource::<lock::ExtSessionLockV1, _, State>(handle, 1, Data(()))
        .unwrap()
}

fn disconnected() -> (wayland_server::Display<State>, State) {
    let (harness, _client) = wm::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut handle = display.handle();
    let (server, socket) = UnixStream::pair().unwrap();
    let origin = Origin::new(&server, &state.consent.policy);
    let first = public(&mut handle, server, origin);
    take_lock(&mut state, first.clone());
    assert!(state.session.lock.owns(&first));
    state.prepare_present();
    state.clock.seq += 1;
    let sequence = state.clock.seq;
    state.lock_frame_shown(sequence);
    // Sibling tests fork helper processes that briefly inherit this fd, so
    // dropping it alone may not hang up; shutdown acts on the shared socket.
    socket.shutdown(std::net::Shutdown::Both).unwrap();
    drop(socket);
    display.dispatch_clients(&mut state).unwrap();
    assert!(state.session.lock.locked());
    assert!(!state.session.lock.has_owner());
    (display, state)
}

fn refuse_public(reexec: bool) {
    let _watchdog = Watchdog::start("public lock peer", HANG_TIMEOUT);
    let (display, mut state) = disconnected();
    let sandbox = Sandbox::new("recovery");
    let path = sandbox.join("peer");
    let listener = UnixListener::bind(&path).unwrap();
    let child = KillOnDrop::spawn(
        Command::new(std::env::current_exe().unwrap())
            .arg("isolated_socket_peer")
            .env("ISOLATED_PEER_PATH", &path),
    )
    .unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    let origin = Origin::new(&peer, &state.consent.policy);
    assert_eq!(origin.pid, Some(child.id()));
    peer.write_all(&[u8::from(reexec)]).unwrap();
    let mut ready = [0];
    peer.read_exact(&mut ready).unwrap();
    assert_eq!(ready, *b"R");
    let other = public(&mut display.handle(), peer, origin);
    take_lock(&mut state, other.clone());
    unlock_from(&mut state, &other);
    assert!(state.session.lock.locked());
    assert!(!state.session.lock.has_owner());
}

#[stilra_unit::test]
fn ordinary_client_cannot_recover_lock() {
    refuse_public(false);
}

#[stilra_unit::test]
fn changing_image_on_an_existing_socket_does_not_authorize_recovery() {
    refuse_public(true);
}

#[stilra_unit::test]
fn supervised_unlock_needs_both_request_and_successful_exit() {
    for (request, succeeds) in [(true, false), (false, true), (true, true)] {
        let (display, mut state) = disconnected();
        state.render.anim.configure(Default::default());
        state.reveal_login();
        assert!(!state.render.anim.scene_overlay());
        let handle = display.handle();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", if succeeds { "exit 0" } else { "exit 1" }]);
        state.session.lock.fixture = Some(command);
        state.session.lock.attempts = 1;
        state.recover_lock(&handle);
        let recovery = state.session.lock.recovery().unwrap();
        let object = recovery
            .client
            .create_resource::<lock::ExtSessionLockV1, _, State>(&handle, 1, Data(()))
            .unwrap();
        take_lock(&mut state, object.clone());
        assert!(state.session.lock.owns(&object));
        assert!(state.session.lock.watcher_managed());
        if request {
            unlock_from(&mut state, &object);
        }
        assert!(state.session.lock.locked());
        assert!(!state.render.anim.scene_overlay());
        state
            .session
            .lock
            .recovery_mut()
            .unwrap()
            .child
            .wait()
            .unwrap();
        state.recover_lock(&handle);
        assert_eq!(state.session.lock.locked(), !(request && succeeds));
    }
}

#[stilra_unit::test]
fn public_lock_cannot_signal_sleep_readiness_or_suppress_retry() {
    let (harness, _client) = wm::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let (server, _peer) = UnixStream::pair().unwrap();
    let origin = Origin::new(&server, &state.consent.policy);
    let public = public(&mut display.handle(), server, origin);
    take_lock(&mut state, public.clone());
    assert!(state.session.lock.locked());
    assert!(!state.session.lock.watcher_managed());
    unlock_from(&mut state, &public);
    assert!(!state.session.lock.watcher_managed());
}

/// Ends the running replacement as a crash, `mapped` seconds after it drew.
fn crash_replacement(state: &mut State, mapped: Option<u64>) {
    let recovery = state.session.lock.recovery_mut().unwrap();
    recovery.child.wait().unwrap();
    recovery.mapped = mapped.map(|secs| monotonic_ns().saturating_sub(secs * 1_000_000_000));
}

fn respawn(state: &mut State, handle: &DisplayHandle) {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "exit 1"]);
    state.session.lock.fixture = Some(command);
    state.recover_lock(handle);
}

#[stilra_unit::test]
fn replacement_that_drew_before_crashing_is_replaced_again() {
    let (display, mut state) = disconnected();
    let handle = display.handle();
    respawn(&mut state, &handle);
    assert!(state.session.lock.recovery().is_some());
    crash_replacement(&mut state, Some(60));
    respawn(&mut state, &handle);
    assert!(state.session.lock.recovery().is_some());
    // Without a mapped surface the next crash uses up an attempt, not all of them.
    crash_replacement(&mut state, None);
    respawn(&mut state, &handle);
    assert!(state.session.lock.recovery().is_some());
    crash_replacement(&mut state, None);
    respawn(&mut state, &handle);
    assert!(
        state.session.lock.recovery().is_none(),
        "unmapped crashes stay capped"
    );
}

#[stilra_unit::test]
fn quick_crash_loop_of_mapped_replacements_waits_before_the_next_one() {
    let (display, mut state) = disconnected();
    let handle = display.handle();
    respawn(&mut state, &handle);
    for _ in 0..3 {
        crash_replacement(&mut state, Some(0));
        respawn(&mut state, &handle);
    }

    assert!(state.session.lock.recovery().is_none());
    state.session.lock.started = Some(monotonic_ns().saturating_sub(31_000_000_000));
    respawn(&mut state, &handle);
    assert!(state.session.lock.recovery().is_some());
}
