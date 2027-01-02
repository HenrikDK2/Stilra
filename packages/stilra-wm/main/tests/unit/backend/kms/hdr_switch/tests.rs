use std::io::{
    Write, {self},
};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;
use stilra_journey::testing::cursor::cursor_state;
use stilra_sys::event::{Poll, Timer, wait_readable};
use wm_backend_display::hdr_switch::{same_output, stage};
use wm_backend_display::start::Start as _;
use wm_kms::planes::Planner;
use wm_state::State;

struct Active {
    card: UnixStream,
    input: UnixStream,
    timer: Timer,
    deadline: Option<u64>,
    pending: Option<u64>,
    held: u32,
    generation: u8,
}

fn active(poll: &Poll) -> (Option<Active>, UnixStream, UnixStream) {
    let (card, card_peer) = UnixStream::pair().unwrap();
    let (input, input_peer) = UnixStream::pair().unwrap();
    poll.watch(card.as_fd(), 6).unwrap();
    poll.watch(input.as_fd(), wm_backend_loop::hotplug::INPUT_TOKEN_BASE)
        .unwrap();
    let timer = Timer::registered(poll, 7).unwrap();
    let deadline = stilra_sys::time::monotonic_ns();
    timer.set_at(deadline).unwrap();
    assert!(wait_readable(timer.as_fd(), Duration::from_secs(1)).unwrap());
    (
        Some(Active {
            card,
            input,
            timer,
            deadline: Some(deadline),
            pending: Some(41),
            held: 3,
            generation: 1,
        }),
        card_peer,
        input_peer,
    )
}

fn configured(state: &mut State) {
    let model = "default".parse().unwrap();
    state.direct.scanout = Some(wm_gpu_frame::scanout::Scanout::fake(
        "default".parse().unwrap(),
        &model,
    ));
    state.direct.planes = Some(Planner::new(model));
    wm_kms::plan::Options::default().start_color(state, None, "kms");
}

#[stilra_unit::test]
fn replacement_must_keep_the_active_connector_and_crtc() {
    let active = (12, 7);
    assert!(same_output(active, active).is_ok());
    for changed in [(13, 7), (12, 8)] {
        assert!(same_output(active, changed).is_err());
    }
}

#[stilra_unit::test]
fn a_preparation_refusal_preserves_the_active_owner_planes_color_and_readiness() {
    let reason = "preparation rejected";
    let (_display, mut state, _client) = cursor_state();
    configured(&mut state);
    let scanout = std::ptr::from_ref(state.direct.scanout.as_deref().unwrap());
    let planner = std::ptr::from_ref(state.direct.planes.as_deref().unwrap());
    let color = std::ptr::from_ref(state.render.color_control.base().unwrap());
    let poll = Poll::new().unwrap();
    let (mut owner, mut card_peer, mut input_peer) = active(&poll);
    let deadline = owner.as_ref().unwrap().deadline;
    let result = stage::<_, ()>(
        &mut owner,
        &mut state,
        |_, _| Err(reason.into()),
        |_| panic!("a rejected preparation cannot disarm the active timer"),
        |_, _, _| panic!("a rejected preparation cannot install anything"),
    );
    assert_eq!(result.unwrap_err().to_string(), reason);
    let active = owner
        .as_ref()
        .expect("active session survives preparation failure");
    assert_eq!(
        (
            active.deadline,
            active.pending,
            active.held,
            active.generation
        ),
        (deadline, Some(41), 3, 1)
    );
    assert_eq!(
        std::ptr::from_ref(state.direct.scanout.as_deref().unwrap()),
        scanout
    );
    assert_eq!(
        std::ptr::from_ref(state.direct.planes.as_deref().unwrap()),
        planner
    );
    assert_eq!(
        std::ptr::from_ref(state.render.color_control.base().unwrap()),
        color
    );
    assert_eq!(poll.try_wait().unwrap(), Some(7));
    active.timer.set_at(0).unwrap();
    card_peer.write_all(&[1]).unwrap();
    assert_eq!(poll.try_wait().unwrap(), Some(6));
    poll.unwatch(active.card.as_fd()).unwrap();
    input_peer.write_all(&[1]).unwrap();
    assert_eq!(
        poll.try_wait().unwrap(),
        Some(wm_backend_loop::hotplug::INPUT_TOKEN_BASE)
    );
}

#[stilra_unit::test]
fn failed_final_disarm_keeps_the_session_and_success_installs_without_reopening_inputs() {
    let (_display, mut state, _client) = cursor_state();
    let poll = Poll::new().unwrap();
    let (mut owner, mut card_peer, mut input_peer) = active(&poll);
    let fds = (
        owner.as_ref().unwrap().card.as_raw_fd(),
        owner.as_ref().unwrap().input.as_raw_fd(),
    );
    let deadline = owner.as_ref().unwrap().deadline;
    let result = stage(
        &mut owner,
        &mut state,
        |_, _| Ok(2),
        |active| {
            wm_backend_display::disarm(active.deadline, || Err(io::Error::other("timer rejected")))
                .map_err(|e| e.to_string())
        },
        |_, _, _| panic!("failed disarm cannot install"),
    );
    assert_eq!(result.unwrap_err().to_string(), "timer rejected");
    assert_eq!(
        owner
            .as_ref()
            .expect("active session survives disarm failure")
            .deadline,
        deadline
    );
    assert_eq!(poll.try_wait().unwrap(), Some(7));
    stage(
        &mut owner,
        &mut state,
        |_, _| Ok(2),
        |active| {
            wm_backend_display::disarm(active.deadline, || active.timer.set_at(0))
                .map_err(|e| e.to_string())
        },
        |active, _, generation| {
            active.generation = generation;
            active.deadline = None;
        },
    )
    .unwrap();
    let active = owner.as_ref().unwrap();
    assert_eq!(active.generation, 2);
    assert_eq!((active.card.as_raw_fd(), active.input.as_raw_fd()), fds);
    assert_eq!((active.pending, active.held), (Some(41), 3));
    assert_eq!(poll.try_wait().unwrap(), None);
    card_peer.write_all(&[1]).unwrap();
    assert_eq!(poll.try_wait().unwrap(), Some(6));
    poll.unwatch(active.card.as_fd()).unwrap();
    input_peer.write_all(&[1]).unwrap();
    assert_eq!(
        poll.try_wait().unwrap(),
        Some(wm_backend_loop::hotplug::INPUT_TOKEN_BASE)
    );
}
