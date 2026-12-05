//! Graph cycle pacing: consumers that read late or keep buffers, and the
//! keepalive of a node another driver runs. The portal must neither spin
//! nor freeze.
use super::streams::{APP, FULL, frame, wait_armed};
use crate::support::{
    ChildId, Flow,
    pipewire::{ConsumerMode, DaemonOptions, StreamId},
    screencast::{PICK_OUTPUT, Session},
};

/// Portal CPU time a waiting stream may use over one window below; a
/// busy loop takes the whole window.
const IDLE_CPU_NS: u64 = 25_000_000;

/// A started share of one output.
struct Share {
    flow: Flow,
    portal: ChildId,
    stream: StreamId,
}

/// Shares one output with `pick`, the daemon answering per `options` and
/// wm asking for a keepalive of `keepalive_ms`.
fn start_share(
    options: DaemonOptions,
    pick: &str,
    extra: &[(&str, &str)],
    keepalive_ms: u32,
) -> Share {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.wm().state.capture.config.keepalive_ms = keepalive_ms;
    flow.attach_pipewire(options);

    let mut environment = vec![("WM_TEST_PORTAL_PICK", pick)];

    environment.extend_from_slice(extra);

    let portal = flow.start_portal(frontend, &environment);
    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);

    wait_armed(&mut flow);

    Share {
        flow,
        portal,
        stream,
    }
}

#[test]
fn unread_frame_waits_for_the_consumer_without_spinning() {
    let options = DaemonOptions {
        consumer: ConsumerMode::Async,
        ..DaemonOptions::default()
    };

    let Share {
        mut flow, stream, ..
    } = start_share(options, "2 output:HEADLESS-1 fps=30", &[], 0);

    flow.wm().produce(0, frame(0xff00_0001, vec![FULL]));

    let first = flow.next_frame(stream);

    assert_eq!(first.first_pixel, Some(0xff00_0001));

    // The consumer finished its cycle without reading the frame: the next
    // one waits in its slot for one fps interval.
    wait_armed(&mut flow);

    let second = flow.wm().produce(0, frame(0xff00_0002, vec![FULL]));
    let empty_before = flow.pipewire().stream_ref(stream).empty_cycles;

    wait_armed(&mut flow);
    flow.pipewire().stream(stream).release();

    // Once read, the waiting frame goes out on the next retry.
    let received = flow.next_frame(stream);
    let empty_cycles = flow.pipewire().stream_ref(stream).empty_cycles - empty_before;

    assert_eq!(received.buffer_id, second);
    assert_eq!(received.first_pixel, Some(0xff00_0002));
    assert!(
        empty_cycles <= 1,
        "{empty_cycles} cycles while the consumer had not read the frame"
    );
}

#[test]
fn held_buffers_come_back_through_empty_cycles() {
    let options = DaemonOptions {
        consumer: ConsumerMode::Hold,
        ..DaemonOptions::default()
    };

    let Share {
        mut flow, stream, ..
    } = start_share(options, PICK_OUTPUT, &[], 0);

    let first = flow.wm().produce(0, frame(0xff00_0000, vec![FULL]));

    flow.next_frame(stream);

    // The consumer keeps every buffer: after the fourth, nothing can be armed.
    for fill in 1..4 {
        wait_armed(&mut flow);
        flow.wm().produce(0, frame(0xff00_0000 + fill, vec![FULL]));
        flow.next_frame(stream);
    }

    assert!(
        flow.wm().armed(0).is_empty(),
        "capture armed in a kept slot"
    );

    // The app returns its oldest buffer; the consumer hands it back in the
    // portal's next cycle and it carries the next frame.
    flow.pipewire().stream(stream).give_back();
    wait_armed(&mut flow);
    assert_eq!(flow.wm().armed(0), [first]);

    flow.wm().produce(0, frame(0xff00_0004, vec![FULL]));

    let received = flow.next_frame(stream);

    assert_eq!(received.buffer_id, first);
    assert_eq!(received.first_pixel, Some(0xff00_0004));
}

#[test]
fn follower_keepalive_does_not_spin() {
    let Share {
        mut flow,
        portal,
        stream,
    } = start_share(
        DaemonOptions::follower(),
        "2 output:HEADLESS-1 fps=10",
        &[("WM_TEST_TIME_SCALE", "50")],
        1000,
    );

    flow.wm().produce(0, frame(0xff00_0001, vec![FULL]));
    flow.pipewire().stream(stream).drive_cycle();
    flow.next_frame(stream);
    flow.pipewire().stream(stream).release();

    // The next capture waits one fps interval: about five keepalive
    // intervals at this time scale, none of which this follower can run.
    let cpu_before = flow.cpu_time_ns(portal);

    wait_armed(&mut flow);

    let cpu_spent = flow.cpu_time_ns(portal) - cpu_before;

    assert!(
        cpu_spent < IDLE_CPU_NS,
        "portal used {cpu_spent} ns of CPU while idle"
    );
    assert!(
        flow.pipewire().stream_ref(stream).frames.is_empty(),
        "a follower resent on its own"
    );
}

#[test]
fn metadata_cursor_has_its_own_buffer() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.wm().state.capture.config.keepalive_ms = 0;
    flow.attach_pipewire(DaemonOptions {
        buffers: 3,
        consumer: ConsumerMode::Hold,
        ..DaemonOptions::default()
    });
    flow.start_portal(frontend, &[("WM_TEST_PORTAL_PICK", PICK_OUTPUT)]);

    let mut session = Session::new(frontend, "meta", APP);
    session.cursor_mode = Some(4);
    assert_eq!(session.share(&mut flow, 2, None).code, 0);

    let stream = flow.pipewire_stream(0);

    for slot in 0..2 {
        wait_armed(&mut flow);
        assert_eq!(flow.wm().produce(0, frame(0xff00_0001, vec![FULL])), slot);
        let received = flow.next_frame(stream);
        assert_eq!(received.buffer_id, slot);
        assert!(received.chunk.size > 0);
    }

    flow.wm().cursor_image(0);
    flow.wm().cursor_move(0, 32, 48);
    let cursor = flow.next_frame(stream);
    assert_eq!(cursor.buffer_id, 2);
    assert_eq!(cursor.chunk.size, 0);
    assert_eq!(cursor.cursor_position, (32, 48));
    assert!(cursor.damage.is_empty());
    assert!(flow.wm().armed(0).is_empty());

    flow.pipewire().stream(stream).give_back();
    wait_armed(&mut flow);
    assert_eq!(flow.wm().produce(0, frame(0xff00_0002, vec![FULL])), 0);
    assert_eq!(flow.next_frame(stream).first_pixel, Some(0xff00_0002));
}
