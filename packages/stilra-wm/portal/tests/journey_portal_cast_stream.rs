//! A ScreenCast stream through the Stilra portal backend to a real PipeWire consumer.
//!
//! The test stands in for xdg-desktop-portal (as in journey_portal_cast.rs), with a private
//! `pipewire` and `wireplumber` beside it. `WM_TEST_PORTAL_PICK` shares the output; Start
//! must answer one stream with its node and serial, and `gst-launch-1.0 pipewiresrc` must
//! negotiate BGRx at the output size, pull the first buffer and see the same pixels as the
//! compositor's frame.
//!
//! Precondition: `pipewire`, `wireplumber` and `gst-launch-1.0` on PATH (the dev shell has
//! them); otherwise the case prints `skipped:` and passes. Not covered, as they need a
//! libpipewire consumer: buffer crop and damage metadata, and the DmaBuf offer.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use stilra_journey::portalshare::{self, Desk, Message, Value, options, response};
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const STREAM: Meta = Meta {
    name: "portal_cast_stream_pipewire",
    risk: "a shared output stream is not offered through PipeWire at the output size in BGRx, \
           delivers no first buffer, or shows pixels that differ from the compositor's frame",
    doc: "docs/usage/capture.md#screen-sharing",
    paths: &[
        "packages/stilra-wm/portal/src/capture",
        "packages/stilra-wm/portal/src/screencast",
        "libs/protocol/pipewire/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: true,
    replaces: "gst pipewiresrc caps and first buffer, consumer pixels against the frame dump",
};
stilra_journey::catalog!(STREAM);

const CAST_IMPL: &str = "org.freedesktop.impl.portal.ScreenCast";
const APP: &str = "org.stilra.JourneyCapture";
const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_1/stream";
const MONITOR: u32 = 1;
const CURSOR_HIDDEN: u32 = 1;
const SIZE: (i32, i32) = (1670, 939);
/// The output tile and the Share button of the picker on that output.
const TILE: (i32, i32) = (515, 493);
const SHARE: (i32, i32) = (1261, 643);

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

fn request(token: &str) -> Value {
    Value::Path(format!(
        "/org/freedesktop/portal/desktop/request/1_1/{token}"
    ))
}

fn cast_call(member: &str, token: &str, tail: Vec<Value>) -> Message {
    let mut body = vec![request(token), Value::Path(SESSION.into())];
    body.extend(tail);

    Desk::impl_call(CAST_IMPL, member, body)
}

/// One ScreenCast call and its portal response results.
fn answer(
    desk: &mut Desk,
    journey: &mut Journey,
    member: &str,
    tail: Vec<Value>,
) -> std::collections::BTreeMap<String, Value> {
    let serial = desk.send(cast_call(member, member, tail));
    let reply = desk.reply(journey, serial);
    let (code, results) = response(&reply);
    assert_eq!(code, 0, "{member} failed: {reply:?}");

    results
}

/// The `pipewire-serial` of the one stream Start answered.
fn serial_of(results: &std::collections::BTreeMap<String, Value>) -> u64 {
    let Some(Value::Array(_, streams)) = results.get("streams") else {
        panic!("no streams in {results:?}");
    };
    let [Value::Struct(stream)] = streams.as_slice() else {
        panic!("expected one stream: {streams:?}");
    };
    let properties = stream[1].as_dict_sv().expect("stream properties");

    match properties.get("pipewire-serial") {
        Some(Value::U64(serial)) => *serial,
        other => panic!("pipewire-serial {other:?}"),
    }
}

fn start_daemons(desk: &mut Desk, journey: &mut Journey, run: &Path) {
    let dir = run.to_str().expect("utf-8 path");
    let env = [("XDG_RUNTIME_DIR", dir), ("PIPEWIRE_RUNTIME_DIR", dir)];

    let socket = run.join("pipewire-0");

    // wireplumber exits (69) when it starts before the pipewire socket exists, so it
    // follows the socket rather than racing the daemon under load.
    for (name, args) in [
        ("pipewire", &[][..]),
        ("wireplumber", &["--profile", "policy"][..]),
    ] {
        let exe = on_path(name).expect("checked before the case");
        let external = journey.connect_external();
        desk.spawn(
            journey,
            exe.to_str().expect("utf-8 path"),
            args,
            &env,
            Some(external),
        );
        desk.until(journey, "the pipewire socket", |_, _| socket.exists());
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one end-to-end case through the portal, pipewire and gst"
)]
fn portal_cast_stream_pipewire() {
    let missing: Vec<_> = ["pipewire", "wireplumber", "gst-launch-1.0"]
        .into_iter()
        .filter(|name| on_path(name).is_none())
        .collect();

    if !missing.is_empty() {
        return eprintln!("skipped: {missing:?} not on PATH");
    }

    let setup = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&STREAM, setup, |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("shared", 0x2a_8c_5e);
        journey.until("the window to map", |j| {
            j.window("shared").content.is_some()
        });
        let [x, y, width, height] = journey.window("shared").content.expect("laid out");
        let mut desk = Desk::start(journey);
        let run = desk.root().join("run");
        std::fs::create_dir_all(&run).expect("runtime dir");
        std::fs::set_permissions(&run, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("runtime dir mode");
        start_daemons(&mut desk, journey, &run);
        let run_text = run.to_str().expect("utf-8 path");
        let env = [("PIPEWIRE_RUNTIME_DIR", run_text)];
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &env);

        let create = vec![Value::String(APP.into()), options(vec![])];
        answer(&mut desk, journey, "CreateSession", create);
        let choose = options(vec![
            ("types", Value::U32(MONITOR)),
            ("cursor_mode", Value::U32(CURSOR_HIDDEN)),
        ]);
        answer(
            &mut desk,
            journey,
            "SelectSources",
            vec![Value::String(APP.into()), choose],
        );
        let start = vec![
            Value::String(APP.into()),
            Value::String(String::new()),
            options(vec![]),
        ];
        let call = desk.send(cast_call("Start", "Start", start));
        desk.until(journey, "the source picker", |j, _| {
            j.layer("wm-share").is_some()
        });
        // The output tile is preselected; its click then the Share button.
        portalshare::click(journey, TILE.0, TILE.1);
        portalshare::click(journey, SHARE.0, SHARE.1);
        let reply = desk.reply(journey, call);
        let (code, results) = response(&reply);
        assert_eq!(code, 0, "Start failed: {reply:?}");
        let serial = serial_of(&results);

        // pipewiresrc negotiates BGRx at the output size and pulls the first buffer.
        let raw = desk.root().join("stream.raw");
        let log = std::fs::File::create(desk.root().join("gst.log")).expect("gst log");
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        let pipeline = format!(
            "-v pipewiresrc target-object={serial} num-buffers=1 \\
             ! video/x-raw,format=BGRx,width={w},height={h} \\
             ! filesink location={}",
            raw.display()
        );
        let mut gst = Command::new(on_path("gst-launch-1.0").expect("checked before the case"))
            .args(pipeline.replace("\\\n", " ").split_whitespace())
            .env("PIPEWIRE_RUNTIME_DIR", run_text)
            .env("XDG_RUNTIME_DIR", run_text)
            .stdin(Stdio::null())
            .stdout(log.try_clone().expect("gst log"))
            .stderr(log)
            .spawn()
            .expect("start gst-launch-1.0");
        let mut status = None;
        desk.until(journey, "gst-launch to pull the first buffer", |_, _| {
            status = gst.try_wait().expect("poll gst-launch");
            status.is_some()
        });
        let text = std::fs::read_to_string(desk.root().join("gst.log")).unwrap_or_default();
        assert!(
            status.is_some_and(|s| s.success()) && text.contains("Got EOS"),
            "gst-launch failed ({status:?}):\n{text}"
        );

        let bytes = std::fs::read(&raw).expect("first buffer");
        assert_eq!(bytes.len(), w * h * 4, "first buffer is not one BGRx frame");

        // The stream shows the window and the wallpaper as the compositor drew them.
        let frame = journey.frame();
        let probes = [
            (5, 5),
            (x + width / 3, y + height / 3),
            (SIZE.0 - 5, SIZE.1 - 5),
        ];

        for (px, py) in probes {
            let at = (py as usize * w + px as usize) * 4;
            let streamed = [bytes[at + 2], bytes[at + 1], bytes[at]];
            let drawn = frame.rgb(px as usize, py as usize);
            let close = streamed.iter().zip(drawn).all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(
                close,
                "pixel ({px},{py}): stream {streamed:?}, frame {drawn:?}"
            );
        }
    });
}
