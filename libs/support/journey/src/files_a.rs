//! Shared by the Files journey cases: launch the app on a private folder with the
//! fixture theme and read its caption pill from frames.

use crate::{Control, Frame, Journey, Pixels, Rect, frame};
use std::path::{Path, PathBuf};

/// Theme colours of the Python fixture config (files_fixture.py `fixture_theme`).
pub const THEME: &str = "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n \
                         separator = #715a8b\n card = #315677\n focus = #19e7f2\n}\n";
/// The caption pill (`accent-soft`).
pub const PILL: u32 = 0x2b527d;

/// Starts Files (`exe`) on `folder` with `extra` config text plus the fixture theme, and
/// waits for its window. Returns the app index.
pub fn launch(journey: &mut Journey, exe: &str, folder: &Path, extra: &str) -> usize {
    start(
        journey,
        exe,
        folder,
        &format!("animations = off\n{extra}"),
        "off",
    )
}

/// [`launch`] with the app's own motion on (scroll glide, flywheel).
pub fn launch_animated(journey: &mut Journey, exe: &str, folder: &Path, extra: &str) -> usize {
    start(journey, exe, folder, extra, "on")
}

fn start(journey: &mut Journey, exe: &str, folder: &Path, config: &str, motion: &str) -> usize {
    CONSUMED.set(0);
    let path = journey.home().join("files-journey.conf");
    std::fs::write(&path, format!("{config}{THEME}")).expect("config");
    let (config, folder) = (
        path.to_str().expect("utf-8"),
        folder.to_str().expect("utf-8"),
    );
    let args = ["--config", config, folder];
    let mut env = vec![("WM_FILES_TRACE", "1"), ("WM_TEST_ANIMATIONS", motion)];

    let bin = if motion == "on" {
        viewer_path(journey)
    } else {
        String::new()
    };

    if motion == "on" {
        env.push(("PATH", bin.as_str()));
    }

    let app = journey.launch_env(exe, &args, &env);
    journey.until("Files to map its window", |journey| {
        journey
            .windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some("files"))
    });

    app
}

/// Makes the Image Viewer an installed handler (its desktop entry in the private data
/// home, a stub `image-viewer` on PATH) so Files opens images in its embedded viewer;
/// returns the PATH for the app.
fn viewer_path(journey: &Journey) -> String {
    use std::os::unix::fs::PermissionsExt;

    let data = std::env::var_os("XDG_DATA_HOME").expect("case data home");
    let apps = Path::new(&data).join("applications");
    std::fs::create_dir_all(&apps).expect("applications dir");
    let entry = "[Desktop Entry]\nType=Application\nName=Image Viewer\nExec=image-viewer %f\n\
                 TryExec=image-viewer\nTerminal=false\nMimeType=image/png;image/jpeg;\n";
    std::fs::write(apps.join("image-viewer.desktop"), entry).expect("desktop entry");
    let bin = journey.home().join(".bin");
    std::fs::create_dir_all(&bin).expect("bin dir");
    let stub = bin.join("image-viewer");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").expect("stub");
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = std::env::var("PATH").unwrap_or_default();

    format!("{}:{path}", bin.display())
}

/// Creates `names` as one-byte files in a new folder `name` under HOME.
pub fn folder(journey: &Journey, name: &str, names: &[String]) -> PathBuf {
    let folder = journey.home().join(name);
    std::fs::create_dir(&folder).expect("fixture folder");

    for file in names {
        std::fs::write(folder.join(file), b"x").expect("fixture file");
    }

    folder
}

/// Starts the native picker (`files --picker-v1 MODE FOLDER NAME 0 [PNG/JPEG filters]`)
/// with tracing on and waits for its window.
pub fn launch_picker(
    journey: &mut Journey,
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
    /// Bytes of the (single) app's log already consumed by [`listed`].
    static CONSUMED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Waits until the app listed `path` with `count` items and presented it, in the log
/// after what an earlier call consumed (one app per case).
pub fn listed(journey: &mut Journey, app: usize, path: &Path, count: usize) {
    consume(journey, app, path, &format!("files-listed n={count} "));
}

/// [`listed`] for any item count.
pub fn listed_dir(journey: &mut Journey, app: usize, path: &Path) {
    consume(journey, app, path, "files-listed ");
}

fn consume(journey: &mut Journey, app: usize, path: &Path, entry: &str) {
    let path = format!("path={:?}", path.to_str().expect("utf-8"));
    journey.until(&format!("Files to list {path} ({entry})"), |j| {
        let log = j.app(app).log_bytes();
        let from = CONSUMED.get().min(log.len());
        let text = String::from_utf8_lossy(&log[from..]).into_owned();
        let mut offset = 0;
        let mut found = false;

        for line in text.split_inclusive('\n') {
            offset += line.len();

            if !found {
                found = line.starts_with(entry) && line.contains(&path);
            } else if line.starts_with("files-presented") {
                CONSUMED.set(from + offset);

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
pub fn logged(journey: &mut Journey, app: usize, line: &str) -> bool {
    String::from_utf8_lossy(&journey.app(app).log_bytes()).contains(line)
}

/// Waits until the app log holds `line`.
pub fn until_logged(journey: &mut Journey, app: usize, line: &str) {
    journey.until(&format!("Files to log {line:?}"), |j| logged(j, app, line));
}

/// Waits until the shown frame stops changing for three consecutive vsyncs (the app
/// finished reacting to earlier input).
pub fn settle(journey: &mut Journey) {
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
}

/// Waits for the picker to exit and checks what it wrote to stdout: the NUL-terminated
/// `paths`, nothing else on a cancel.
pub fn picked(journey: &mut Journey, app: usize, paths: &[Vec<u8>]) {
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
pub fn click(journey: &mut Journey, x: i32, y: i32) {
    use crate::{BUTTON_LEFT, Input};
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
    journey.frames(1);
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: true,
    });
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
    before
        .pixels(rect)
        .map(|(_, _, p)| p)
        .eq(after.pixels(shifted).map(|(_, _, p)| p))
}

/// A 24x24 solid-colour PNG (stored deflate), what the viewer cases open.
pub fn png(color: [u8; 3]) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;

        for &byte in bytes {
            crc ^= u32::from(byte);

            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    crc >> 1 ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }

        !crc
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let body: Vec<u8> = kind.iter().chain(data).copied().collect();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }

    let raw: Vec<u8> = (0..24)
        .flat_map(|_| std::iter::once(0).chain(color.repeat(24)))
        .collect();
    let (mut a, mut b) = (1u32, 0u32);

    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }

    let mut zlib = vec![0x78, 0x01, 1];
    zlib.extend((raw.len() as u16).to_le_bytes());
    zlib.extend((!(raw.len() as u16)).to_le_bytes());
    zlib.extend(&raw);
    zlib.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let header = [0, 0, 0, 24, 0, 0, 0, 24, 8, 2, 0, 0, 0];
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);

    out
}

/// One vsync, waiting for the app's frame when it draws one (`files-frame` trace).
pub fn tick(journey: &mut Journey, app: usize) {
    let frames = |j: &mut Journey| scrolls(&j.app(app).log()).len();
    let before = frames(journey);
    let mut calls = 0;
    journey.until("a Files frame", |j| {
        calls += 1;
        frames(j) > before || calls > 3
    });
}

/// Like `until_frame`, one vsync at a time with the app answering each (for motion).
pub fn until_motion(
    journey: &mut Journey,
    app: usize,
    what: &str,
    mut ready: impl FnMut(&Frame) -> bool,
) -> Frame {
    for _ in 0..600 {
        let frame = journey.frame();

        if ready(&frame) {
            return frame;
        }

        tick(journey, app);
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
