//! Shared by the Files journey cases: launch the app on a private folder with the
//! fixture theme and read its caption pill from frames.

mod fixture;
pub use fixture::{FilesFixture, RunningFiles};

use crate::{Frame, Journey, Pixels, Rect, frame};
use std::path::{Path, PathBuf};
use stilra_wm_control::Compositor;

/// Theme colours of the Python fixture config (files_fixture.py `fixture_theme`).
pub const THEME: &str = "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n \
                         separator = #715a8b\n card = #315677\n focus = #19e7f2\n}\n";
/// The caption pill (`accent-soft`).
pub const PILL: u32 = 0x2b527d;

/// Starts Files (`exe`) on `folder` with `extra` config text plus the fixture theme, and
/// waits for its window. Returns the app index.
pub fn launch<C: Compositor>(
    journey: &mut Journey<C>,
    exe: &str,
    folder: &Path,
    extra: &str,
) -> usize {
    FilesFixture::themed(exe)
        .settings(extra)
        .launch(journey, folder)
        .app
}

/// Legacy animated fixture, including its installed viewer handler. For motion
/// alone use [FilesFixture::animated] without [FilesFixture::with_viewer].
pub fn launch_animated<C: Compositor>(
    journey: &mut Journey<C>,
    exe: &str,
    folder: &Path,
    extra: &str,
) -> usize {
    FilesFixture::themed(exe)
        .settings(extra)
        .animated()
        .with_viewer()
        .launch(journey, folder)
        .app
}

/// Makes the Image Viewer an installed handler (its desktop entry in the private data
/// home, a stub `stilra-image-viewer` on PATH) so Files opens images in its embedded viewer;
/// returns the PATH for the app.
fn viewer_path<C: Compositor>(journey: &Journey<C>) -> String {
    use std::os::unix::fs::PermissionsExt;

    let data = std::env::var_os("XDG_DATA_HOME").expect("case data home");
    let apps = Path::new(&data).join("applications");
    std::fs::create_dir_all(&apps).expect("applications dir");
    let entry = "[Desktop Entry]\nType=Application\nName=Image Viewer\nExec=stilra-image-viewer %f\n\
                 TryExec=stilra-image-viewer\nTerminal=false\nMimeType=image/png;image/jpeg;\n";
    std::fs::write(apps.join("image-viewer.desktop"), entry).expect("desktop entry");
    let bin = journey.home().join(".bin");
    std::fs::create_dir_all(&bin).expect("bin dir");
    let stub = bin.join("stilra-image-viewer");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").expect("stub");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = std::env::var("PATH").unwrap_or_default();

    format!("{}:{path}", bin.display())
}

/// Creates `names` as one-byte files in a new folder `name` under HOME, replacing a
/// folder an earlier step of a merged case left there.
pub fn folder<C: Compositor>(journey: &Journey<C>, name: &str, names: &[String]) -> PathBuf {
    let folder = journey.home().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir(&folder).expect("fixture folder");

    for file in names {
        std::fs::write(folder.join(file), b"x").expect("fixture file");
    }

    folder
}

/// Starts the native picker (`files --picker-v1 MODE FOLDER NAME 0 [PNG/JPEG filters]`)
/// with tracing on and waits for its window.
pub fn launch_picker<C: Compositor>(
    journey: &mut Journey<C>,
    exe: &str,
    mode: &str,
    folder: &Path,
    name: &str,
) -> usize {
    let folder = folder.to_str().expect("utf-8");
    let mut args = vec!["--picker-v1", mode, folder, name, "0"];

    if matches!(mode, "single" | "multiple") {
        args.extend(["PNG", "1", "png", "0", "0", "JPEG", "1", "jpeg", "0", "0"]);
    }

    let app = journey.launch_env(exe, &args, &[("WM_FILES_TRACE", "1")]);
    journey.until("the picker to map its window", |j| {
        j.windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some("files"))
    });

    app
}

/// Whether the app log holds `needle`.
fn has(log: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && log.windows(needle.len()).any(|window| window == needle)
}

thread_local! {
    /// The app whose log [`listed`] last consumed, and the bytes of it consumed; a
    /// different app (a later step of a merged case) starts from its own beginning.
    static CONSUMED: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// Waits until the app listed `path` with `count` items and presented it, in the log
/// after what an earlier call consumed (per app).
pub fn listed<C: Compositor>(journey: &mut Journey<C>, app: usize, path: &Path, count: usize) {
    consume(journey, app, path, &format!("files-listed n={count} "));
}

/// [`listed`] for any item count.
pub fn listed_dir<C: Compositor>(journey: &mut Journey<C>, app: usize, path: &Path) {
    consume(journey, app, path, "files-listed ");
}

fn consume<C: Compositor>(journey: &mut Journey<C>, app: usize, path: &Path, entry: &str) {
    let path = format!("path={:?}", path.to_str().expect("utf-8"));
    journey.until(&format!("Files to list {path} ({entry})"), |j| {
        let log = j.app(app).log_bytes();
        let (last, consumed) = CONSUMED.get();
        let from = if last == app {
            consumed.min(log.len())
        } else {
            0
        };
        let text = String::from_utf8_lossy(&log[from..]).into_owned();
        let mut offset = 0;
        let mut found = false;

        for line in text.split_inclusive('\n') {
            offset += line.len();

            if !found {
                found = line.starts_with(entry) && line.contains(&path);
            } else if line.starts_with("files-presented") {
                CONSUMED.set((app, from + offset));

                return true;
            }
        }

        false
    });
}

/// The middle of the first run of `run` pixels of `color` in `rect` (top to bottom).
pub fn first_run(frame: &Frame, rect: Rect, color: [u8; 3], run: usize) -> Option<(i32, i32)> {
    let y = *frame.rows_with_run(rect, color, 0, run).first()?;
    let mut length = 0;

    for (x, row, pixel) in frame.pixels([rect[0], y, rect[2], 1]) {
        length = if pixel == color && row == y {
            length + 1
        } else {
            0
        };

        if length >= run {
            return Some((x - run as i32 / 2, y));
        }
    }

    None
}

/// Whether the app log contains `line`.
pub fn logged<C: Compositor>(journey: &mut Journey<C>, app: usize, line: &str) -> bool {
    String::from_utf8_lossy(&journey.app(app).log_bytes()).contains(line)
}

/// Waits until the app log holds `line`.
pub fn until_logged<C: Compositor>(journey: &mut Journey<C>, app: usize, line: &str) {
    journey.until(&format!("Files to log {line:?}"), |j| logged(j, app, line));
}

/// Waits until the shown frame stops changing for three consecutive vsyncs (the app
/// finished reacting to earlier input).
pub fn settle<C: Compositor>(journey: &mut Journey<C>) {
    settled_frame(journey);
}

/// Returns the last frame observed by the same wait as [`settle`].
pub fn settled_frame<C: Compositor>(journey: &mut Journey<C>) -> Frame {
    let mut last: Option<Frame> = None;
    let mut still = 0;
    journey.until("the window to stop changing", |j| {
        let frame = j.frame();
        still = match &last {
            Some(before) if before.bgra == frame.bgra => still + 1,
            _ => 0,
        };
        last = Some(frame);
        still >= 3
    });
    last.expect("the settled frame")
}

/// Waits for the picker to exit and checks what it wrote to stdout: the NUL-terminated
/// `paths`, nothing else on a cancel.
pub fn picked<C: Compositor>(journey: &mut Journey<C>, app: usize, paths: &[Vec<u8>]) {
    assert!(journey.until_exit(app), "the picker exits cleanly");
    let log = journey.app(app).log_bytes();
    let nuls = log.iter().filter(|&&byte| byte == 0).count();
    assert_eq!(nuls, paths.len(), "picker result paths");
    let expected: Vec<u8> = paths
        .iter()
        .flat_map(|p| p.iter().chain([&0u8]))
        .copied()
        .collect();
    assert!(
        paths.is_empty() || has(&log, &expected),
        "picker result {expected:?} not in output"
    );
}

/// A left click at `(x, y)`: move, press, release (the app sees them in order).
pub fn click<C: Compositor>(journey: &mut Journey<C>, x: i32, y: i32) {
    drag(journey, (x, y), (x, y));
}

/// Press at `from`, move with the left button held and release at `to`.
pub fn drag<C: Compositor>(journey: &mut Journey<C>, from: (i32, i32), to: (i32, i32)) {
    use crate::{BUTTON_LEFT, Input};
    let point = |(x, y)| Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    };
    journey.input(point(from));
    journey.frames(1);
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: true,
    });
    if from != to {
        journey.frames(1);
        journey.input(point(to));
        journey.frames(1);
    }
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: false,
    });
}

/// Scroll offsets of the `files-frame` trace lines in an app log (`WM_FILES_TRACE`).
pub fn scrolls(log: &str) -> Vec<i64> {
    log.lines()
        .filter(|line| line.starts_with("files-frame "))
        .filter_map(|line| {
            line.split_whitespace()
                .find_map(|f| f.strip_prefix("scroll="))
        })
        .filter_map(|value| value.parse().ok())
        .collect()
}

/// Whether `rect` of `before` and `shifted` of `after` hold identical pixels.
pub fn same(before: &Frame, rect: Rect, after: &Frame, shifted: Rect) -> bool {
    if rect == shifted && before.width == after.width && before.height == after.height {
        return !frame::differs(before, after, rect, 0);
    }

    before
        .pixels(rect)
        .map(|(_, _, p)| p)
        .eq(after.pixels(shifted).map(|(_, _, p)| p))
}

/// Whether `rect` of `before` and `shifted` of `after` match within `tolerance` per channel:
/// for rows over the photo wallpaper, whose backdrop differs a little from row to row.
pub fn same_within(
    before: &Frame,
    rect: Rect,
    after: &Frame,
    shifted: Rect,
    tolerance: u8,
) -> bool {
    before
        .pixels(rect)
        .map(|(_, _, p)| p)
        .zip(after.pixels(shifted).map(|(_, _, p)| p))
        .all(|(a, b)| frame::distance(a, b) <= tolerance)
}

/// A 24x24 solid-colour PNG, what the viewer cases open.
pub fn png([r, g, b]: [u8; 3]) -> Vec<u8> {
    crate::files_b::solid_png(u32::from_be_bytes([0, r, g, b]))
}

/// Frozen-clock rounds without a wakeup or app CPU time after which an app that did
/// not acknowledge a vsync counts as idle (it had nothing to draw).
const IDLE_ROUNDS: u32 = 3;

/// Unacknowledged vsyncs in a row after which `until_motion` gives up: the app went
/// idle without reaching the state.
const IDLE_TICKS: u32 = 30;

/// One vsync, then serves with the clock frozen until the app acknowledges it (a frame
/// or idle trace line), or stays quiet without one (nothing to draw). A wait on a
/// starved app (busy or using CPU) is never cut short. Returns whether it answered.
/// Apps read real time plus skips, so real time spent here moves their motion too:
/// return as soon as the answer is in.
pub fn tick<C: Compositor>(journey: &mut Journey<C>, app: usize) -> bool {
    let acks = |j: &mut Journey<C>| {
        j.app(app)
            .log()
            .lines()
            .filter(|l| l.starts_with("files-frame ") || l.starts_with("files-idle"))
            .count()
    };

    let before = acks(journey);
    journey.frames(1);
    let mut cpu = journey.app(app).cpu_ticks();
    let mut quiet = 0;

    while acks(journey) == before {
        if quiet >= IDLE_ROUNDS {
            return false;
        }

        let busy = journey.serve();
        let used = journey.app(app).cpu_ticks();
        quiet = if busy || used != cpu { 0 } else { quiet + 1 };
        cpu = used;
    }

    true
}

/// Like `until_frame`, one vsync at a time with the app answering each (for motion).
/// Bounded by vsyncs, never by real time.
pub fn until_motion<C: Compositor>(
    journey: &mut Journey<C>,
    app: usize,
    what: &str,
    mut ready: impl FnMut(&Frame) -> bool,
) -> Frame {
    let mut idle = 0;

    for _ in 0..600 {
        let frame = journey.frame();

        if ready(&frame) {
            return frame;
        }

        idle = if tick(journey, app) { 0 } else { idle + 1 };

        if idle >= IDLE_TICKS {
            journey.shot("timeout");
            panic!("waiting for {what}: the app went idle ({IDLE_TICKS} vsyncs unanswered)");
        }
    }

    journey.shot("timeout");
    panic!("waiting for {what}: not reached in 600 vsyncs");
}

/// The pixel at `(x, y)`.
pub fn pixel(frame: &Frame, x: i32, y: i32) -> [u8; 3] {
    frame
        .pixels([x, y, 1, 1])
        .next()
        .map_or([0; 3], |(_, _, p)| p)
}

/// First x and one past the last x of `color` on row `y`.
pub fn span(frame: &Frame, y: i32, color: [u8; 3]) -> Option<(i32, i32)> {
    let width = frame.width as i32;
    let mut hits = frame
        .pixels([0, y, width, 1])
        .filter(|&(_, _, p)| p == color)
        .map(|(x, _, _)| x);
    let first = hits.next()?;

    Some((first, hits.last().unwrap_or(first) + 1))
}

/// Rows of `area` holding the caption pill, and the pill's column span on them.
pub fn pill_box(frame: &Frame, area: Rect) -> (Vec<i32>, Option<(i32, i32)>) {
    let rows = frame.rows_with_run(area, frame::rgb(PILL), 0, 4);
    let mut span: Option<(i32, i32)> = None;

    for (x, y, pixel) in frame.pixels(area) {
        if pixel == frame::rgb(PILL) && rows.contains(&y) {
            span = Some(span.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
        }
    }

    (rows, span)
}
