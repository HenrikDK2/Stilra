//! ScreenCast streams end to end: fake frontend, fake wm, the real portal
//! and a fake PipeWire daemon whose consumer reads the published frames.
use crate::support::{
    Flow, PeerId, Response,
    pipewire::DaemonOptions,
    screencast::{PICK_OUTPUT, Session},
    string,
    wm_capture::{FORMAT_ARGB8888, FORMAT_XRGB8888, Rect},
    wm_frames::FrameSpec,
};

use stilra_dbus::{Kind, Message, Value};
use stilra_pipewire::{meta::Region, node::VideoFormat, pod::ids};

pub(super) const APP: &str = "com.discordapp.Discord";

/// Match rule for Session signals.
const SESSION_SIGNALS: &str = "type='signal',interface='org.freedesktop.impl.portal.Session'";

/// `wm_share_session_v1.reason` values.
const REASON_CLIENT: u32 = 0;
const REASON_USER: u32 = 1;
const REASON_VERSION: u32 = 4;

/// `wm_share_v1.memory` memfd bit.
const MEMORY_MEMFD: u32 = 1;

pub(super) const FULL: Rect = Rect::new(0, 0, 1920, 1080);

/// Portal with a fake wm and fake daemon; the frontend shares one output.
fn shared(
    options: DaemonOptions,
    pick: &str,
    extra: &[(&str, &str)],
) -> (Flow, PeerId, Session, Response) {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.attach_pipewire(options);

    let mut environment = vec![("WM_TEST_PORTAL_PICK", pick)];

    environment.extend_from_slice(extra);
    flow.start_portal(frontend, &environment);

    let mut session = Session::new(frontend, "s1", APP);
    let started = session.share(&mut flow, 2, None);

    (flow, frontend, session, started)
}

/// The Start reply's single stream: node id and properties.
fn only_stream(started: &Response) -> (u32, std::collections::BTreeMap<String, Value>) {
    let Some(Value::Array(_, streams)) = started.results.get("streams") else {
        panic!("no streams in {:?}", started.results);
    };

    let [Value::Struct(fields)] = streams.as_slice() else {
        panic!("streams {streams:?}");
    };

    let [Value::U32(node), properties] = fields.as_slice() else {
        panic!("stream {fields:?}");
    };

    (*node, crate::support::dict(properties))
}

/// Waits until wm has an armed capture for the first session.
pub(super) fn wait_armed(flow: &mut Flow) {
    flow.until(|flow| {
        let wm = flow.wm.as_ref().unwrap();

        wm.state
            .capture
            .sessions
            .first()
            .is_some_and(|session| !session.armed.is_empty())
    });
}

fn region(rect: Rect) -> Region {
    Region {
        x: rect.x as i32,
        y: rect.y as i32,
        width: rect.width,
        height: rect.height,
    }
}

pub(super) fn frame(fill: u32, damage: Vec<Rect>) -> FrameSpec {
    FrameSpec {
        damage,
        crop: FULL,
        fill,
    }
}

#[test]
fn output_stream_publishes_wm_frames_with_metas() {
    let (mut flow, _, session, started) = shared(DaemonOptions::default(), PICK_OUTPUT, &[]);

    // Start replied with the bound node and its object.serial.
    assert_eq!(started.code, 0);

    let (node, properties) = only_stream(&started);

    assert_eq!(node, 42);
    assert_eq!(properties.get("pipewire-serial"), Some(&Value::U64(4242)));

    let stream = flow.pipewire_stream(0);

    // PipeWire Start: one pool of the negotiated buffer count, full damage
    // requested, one capture armed.
    wait_armed(&mut flow);

    let record = flow.wm().session(0).clone();

    assert_eq!(record.app_id, APP);
    assert_eq!(record.pools.len(), 1);
    assert_eq!(record.pools[0].slots, 4);
    assert_eq!(record.pools[0].fourcc, FORMAT_XRGB8888);
    assert_eq!(
        (record.pools[0].max_width, record.pools[0].max_height),
        (1920, 1080)
    );
    assert_eq!(record.refreshes, 1);
    assert_eq!(record.transports, [MEMORY_MEMFD]);
    assert_eq!(record.armed.len(), 1, "one capture pending at a time");

    let buffers = flow
        .pipewire()
        .stream_ref(stream)
        .port_buffers()
        .unwrap()
        .len();

    assert_eq!(buffers, 4, "PortBuffers carries every wm slot");

    // A frame goes to the consumer with header, crop, damage and pixels.
    let damage = Rect::new(10, 20, 30, 40);
    let slot = flow.wm().produce(0, frame(0xff11_2233, vec![damage]));
    let received = flow.next_frame(stream);

    assert_eq!(received.buffer_id, slot);
    assert_eq!(received.header.seq, 1);
    assert_eq!(received.crop, region(FULL));
    assert_eq!(received.damage, [region(damage)]);
    assert_eq!(received.first_pixel, Some(0xff11_2233));
    assert_eq!(received.chunk.stride, 1920 * 4);

    // The next capture is armed in another slot; the next frame follows
    // once the consumer released the first.
    wait_armed(&mut flow);
    flow.pipewire().stream(stream).release();

    let second = flow.wm().produce(0, frame(0xff44_5566, vec![FULL]));
    let received = flow.next_frame(stream);

    assert_ne!(second, slot);
    assert_eq!(received.buffer_id, second);
    assert_eq!(received.header.seq, 2);
    assert_eq!(received.first_pixel, Some(0xff44_5566));

    // Session.Close: wm session stopped (client), node removed.
    session.send_close(&mut flow);
    flow.until(|flow| {
        flow.wm.as_ref().unwrap().state.capture.sessions[0]
            .stopped
            .is_some()
    });
    assert_eq!(flow.wm().session(0).stopped, Some(REASON_CLIENT));
    flow.wait_stream(stream, |stream| stream.closed);
}

#[test]
fn pipewire_version_mismatch_fails_start_and_stops_wm_session() {
    let options = DaemonOptions {
        version: "1.6.10".into(),
        ..DaemonOptions::default()
    };

    let (mut flow, _, _, started) = shared(options, PICK_OUTPUT, &[]);

    assert_eq!(started.code, 2);
    flow.until(|flow| {
        flow.wm.as_ref().unwrap().state.capture.sessions[0]
            .stopped
            .is_some()
    });
    assert_eq!(flow.wm().session(0).stopped, Some(REASON_VERSION));
}

#[test]
fn wm_stop_closes_the_started_session() {
    let (mut flow, frontend, session, started) = shared(DaemonOptions::default(), PICK_OUTPUT, &[]);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);
    let add_match = Message::bus("AddMatch", vec![string(SESSION_SIGNALS)]);

    assert_eq!(flow.call(frontend, add_match).kind, Kind::Return);
    wait_armed(&mut flow);
    flow.wm().stop_session(0, REASON_USER);

    let closed = flow.receive(frontend, |message| {
        message.member.as_deref() == Some("Closed")
            && message.path.as_deref() == Some(session.handle.as_str())
    });

    assert!(closed.body.is_empty());
    flow.wait_stream(stream, |stream| stream.closed);
}

#[test]
fn extra_viewers_reported_and_suspend_keeps_the_pool() {
    let (mut flow, _, _, started) = shared(DaemonOptions::default(), PICK_OUTPUT, &[]);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);

    wait_armed(&mut flow);

    // A second consumer links: listed in wm, no frames.
    flow.pipewire().stream(stream).add_extra_mix(1, 60);
    flow.until(|flow| {
        !flow.wm.as_ref().unwrap().state.capture.sessions[0]
            .viewers_added
            .is_empty()
    });
    assert_eq!(flow.wm().session(0).viewers_added[0].0, 1);

    flow.pipewire().stream(stream).remove_mix(1);
    flow.until(|flow| {
        !flow.wm.as_ref().unwrap().state.capture.sessions[0]
            .viewers_removed
            .is_empty()
    });
    assert_eq!(flow.wm().session(0).viewers_removed, [1]);

    // Suspend clears format and buffers; renegotiation reuses wm's slots.
    flow.pipewire().stream(stream).suspend();
    flow.pipewire()
        .stream(stream)
        .send_format(stilra_pipewire::pod::Rectangle {
            width: 1920,
            height: 1080,
        });
    flow.wait_stream(stream, |stream| stream.port_buffers_count() == 2);
    flow.pipewire().stream(stream).start();

    // Start asks wm for a refresh; the capture armed before the suspend
    // stays pending in wm and is not armed again.
    flow.until(|flow| flow.wm.as_ref().unwrap().state.capture.sessions[0].refreshes >= 2);
    assert_eq!(flow.wm().armed(0), [0], "one capture pending");

    let slot = flow.wm().produce(0, frame(0xff00_ff00, vec![FULL]));
    let received = flow.next_frame(stream);

    assert_eq!(received.buffer_id, slot);
    assert_eq!(flow.wm().session(0).pools.len(), 1, "no wm reallocation");
}

#[test]
fn wm_renegotiation_refreshes_the_announced_formats() {
    let (mut flow, _, _, started) = shared(DaemonOptions::default(), PICK_OUTPUT, &[]);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);

    wait_armed(&mut flow);

    let announced = |stream: &crate::support::pipewire::Stream| {
        stream.announced().map(|params| params.format_ids())
    };

    assert_eq!(
        announced(flow.pipewire().stream(stream)),
        Some(vec![VideoFormat::Bgrx.spa_id()])
    );

    // wm now also offers ARGB8888: the consumer sees both.
    flow.wm().renegotiate_formats(0, vec![FORMAT_ARGB8888]);
    flow.wait_stream(stream, |stream| {
        announced(stream) == Some(vec![VideoFormat::Bgrx.spa_id(), VideoFormat::Bgra.spa_id()])
    });

    // A readable HDR output adds a separate MemFd offer with explicit PQ colorimetry.
    flow.wm()
        .renegotiate_formats(0, vec![u32::from_le_bytes(*b"XR30")]);
    flow.wait_stream(stream, |stream| {
        stream.announced().is_some_and(|params| {
            params.objects().into_iter().any(|object| {
                object.id() == ids::param::ENUM_FORMAT
                    && object.find(ids::format::VIDEO_FORMAT).is_some_and(|prop| {
                        prop.value.as_id() == Ok(VideoFormat::Xrgb2101010Pq.spa_id())
                    })
                    && object.find(ids::format::VIDEO_MODIFIER).is_none()
                    && [
                        (ids::format::VIDEO_COLOR_RANGE, 1),
                        (ids::format::VIDEO_COLOR_MATRIX, 1),
                        (ids::format::VIDEO_TRANSFER_FUNCTION, 14),
                        (ids::format::VIDEO_COLOR_PRIMARIES, 7),
                    ]
                    .into_iter()
                    .all(|(key, value)| {
                        object
                            .find(key)
                            .is_some_and(|prop| prop.value.as_id() == Ok(value))
                    })
            })
        })
    });
}

#[test]
fn follower_publishes_when_the_driver_wakes_it() {
    let (mut flow, _, _, started) = shared(DaemonOptions::follower(), PICK_OUTPUT, &[]);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);

    wait_armed(&mut flow);

    let slot = flow.wm().produce(0, frame(0xff12_3456, vec![FULL]));

    // Nothing is published until the other driver runs a cycle.
    flow.pipewire().stream(stream).drive_cycle();

    let received = flow.next_frame(stream);

    assert_eq!(received.buffer_id, slot);
    assert_eq!(received.first_pixel, Some(0xff12_3456));
}

#[test]
fn keepalive_resends_the_last_frame() {
    let mut flow = Flow::new();
    let frontend = flow.frontend();

    flow.attach_wm();
    flow.wm().state.capture.config.keepalive_ms = 1000;
    flow.attach_pipewire(DaemonOptions::default());
    flow.start_portal(
        frontend,
        &[
            ("WM_TEST_PORTAL_PICK", PICK_OUTPUT),
            ("WM_TEST_TIME_SCALE", "50"),
        ],
    );

    let started = Session::new(frontend, "s1", APP).share(&mut flow, 2, None);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);

    wait_armed(&mut flow);

    let slot = flow.wm().produce(0, frame(0xff77_7777, vec![FULL]));
    let first = flow.next_frame(stream);

    flow.pipewire().stream(stream).release();

    // No new frame from wm: the same buffer goes out again.
    let resent = flow.next_frame(stream);

    assert_eq!(first.buffer_id, slot);
    assert_eq!(resent.buffer_id, slot);
    assert_eq!(resent.header.seq, first.header.seq);
}

#[test]
fn fps_option_delays_the_next_capture() {
    let pick = "2 output:HEADLESS-1 fps=30";
    let (mut flow, _, _, started) = shared(DaemonOptions::default(), pick, &[]);

    assert_eq!(started.code, 0);

    let stream = flow.pipewire_stream(0);

    wait_armed(&mut flow);
    flow.wm().produce(0, frame(0xff00_0001, vec![FULL]));

    let first = flow.next_frame(stream);

    // Throttled: no capture is armed right after the frame.
    assert!(
        flow.wm().armed(0).is_empty(),
        "capture armed before the fps interval"
    );

    wait_armed(&mut flow);
    flow.pipewire().stream(stream).release();
    flow.wm().produce(0, frame(0xff00_0002, vec![FULL]));

    let second = flow.next_frame(stream);

    // 30 fps cap at 60 Hz: at least one interval minus half a refresh.
    let gap = second.signal_time.saturating_sub(first.signal_time);

    assert!(
        gap >= 1_000_000_000 / 30 - 1_000_000_000 / 120,
        "gap {gap} ns"
    );
}
