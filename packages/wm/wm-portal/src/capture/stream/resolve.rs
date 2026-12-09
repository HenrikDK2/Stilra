//! Turns a grant or picker [`Selection`] into what wm needs: a source with
//! wm names and handles, session options, and the numbers the Start reply
//! and the PipeWire node need (rate cap, logical position and size).
use crate::{
    capture::{CaptureSource, ToplevelInfo, Topology},
    grants::source::{Rect, Selection, Source, UltrawidePart},
};

use stilra_share_protocol::picker::{Output, OutputMode};

/// `wm_share_v1.cursor_mode` bits (same as ScreenCast).
const CURSOR_HIDDEN: u32 = 1;
const CURSOR_EMBEDDED: u32 = 2;
pub const CURSOR_METADATA: u32 = 4;

/// `wm_share_v1.size_mode` values.
const SIZE_MODE_FIT: u32 = 0;
const SIZE_MODE_RESIZE: u32 = 1;

/// `wm_share_v1.ultrawide_part` values.
const PART_CENTER: u32 = 0;
const PART_LEFT: u32 = 1;
const PART_RIGHT: u32 = 2;

/// Output scale unit of picker events (1/120).
const SCALE_UNIT: u32 = 120;

/// The `1080p` stream size bound.
const FHD: (u32, u32) = (1920, 1080);

/// Refresh assumed when wm reports none.
const FALLBACK_REFRESH_HZ: u32 = 60;

/// Everything a stream needs to create its wm session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub source: CaptureSource,
    pub switchable: bool,
    pub cursor_mode: u32,
    pub size_mode: u32,
    /// Buffer pixels; 0x0 lets wm choose from config.
    pub stream_size: (u32, u32),
    /// Refresh of the source's output, whole Hz.
    pub refresh_hz: u32,
    /// Option `fps`, if set.
    pub fps: Option<u32>,
    /// Logical position and size for the Start reply.
    pub position: (i32, i32),
    pub size: (i32, i32),
}

/// `None` when the source's output or window is gone or excluded.
pub fn resolve(
    selection: &Selection,
    requested_cursor: u32,
    topology: &Topology,
) -> Option<Resolved> {
    let (source, output, logical) = locate(&selection.source, topology)?;
    let mode = output.mode;
    let options = &selection.options;

    let cursor_mode = match options.cursor.as_deref() {
        Some("hidden") => CURSOR_HIDDEN,
        Some("embedded") => CURSOR_EMBEDDED,
        Some(_) => CURSOR_METADATA,
        None if requested_cursor == CURSOR_HIDDEN => CURSOR_HIDDEN,
        None if requested_cursor == CURSOR_METADATA => CURSOR_METADATA,
        None => CURSOR_EMBEDDED,
    };

    let size_mode = match options.resize.as_deref() {
        Some("resize") => SIZE_MODE_RESIZE,
        _ => SIZE_MODE_FIT,
    };

    let refresh_hz = match mode.refresh_mhz / 1000 {
        0 => FALLBACK_REFRESH_HZ,
        hz => hz,
    };

    Some(Resolved {
        source,
        switchable: options.switchable,
        cursor_mode,
        size_mode,
        stream_size: stream_size(options.size.as_deref(), logical, mode.scale),
        refresh_hz,
        fps: options.fps,
        position: (mode.x + logical.x, mode.y + logical.y),
        size: (logical.width as i32, logical.height as i32),
    })
}

/// wm source, its output, and its logical rectangle (output-local).
fn locate<'a>(
    source: &Source,
    topology: &'a Topology,
) -> Option<(CaptureSource, &'a Output, Rect)> {
    match source {
        Source::Output { name } => {
            let output = find_output(topology, name)?;
            let rect = Rect {
                x: 0,
                y: 0,
                width: output.mode.width,
                height: output.mode.height,
            };

            Some((CaptureSource::Output { name: name.clone() }, output, rect))
        }
        Source::Region { output, rect, pin } => {
            let info = find_output(topology, output)?;

            let pin = match pin {
                Some(app_id) => newest(topology, |toplevel| toplevel.app_id == *app_id)?.handle,
                None => 0,
            };

            let source = CaptureSource::Region {
                output: output.clone(),
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                pin,
            };

            Some((source, info, *rect))
        }
        Source::Ultrawide { output, part } => {
            let info = find_output(topology, output)?;
            let (part, rect) = ultrawide(info.mode, *part);

            let source = CaptureSource::Ultrawide {
                output: output.clone(),
                part,
            };

            Some((source, info, rect))
        }
        Source::Toplevel {
            app_id,
            title_glob,
            handle,
        } => {
            let toplevel = newest(topology, |toplevel| {
                toplevel.app_id == *app_id
                    && handle.map_or_else(
                        || glob_matches(title_glob, &toplevel.title),
                        |handle| toplevel.handle == handle,
                    )
            })?;

            let output = find_output(topology, &toplevel.output)?;
            let rect = Rect {
                x: toplevel.x,
                y: toplevel.y,
                width: toplevel.width,
                height: toplevel.height,
            };

            let source = CaptureSource::Toplevel {
                handle: toplevel.handle,
            };

            Some((source, output, rect))
        }
    }
}

fn find_output<'a>(topology: &'a Topology, name: &str) -> Option<&'a Output> {
    topology.outputs.named(name)
}

/// Most recently focused capturable toplevel matching `wanted`.
fn newest(topology: &Topology, wanted: impl Fn(&ToplevelInfo) -> bool) -> Option<&ToplevelInfo> {
    topology
        .toplevels
        .iter()
        .filter(|toplevel| toplevel.excluded_by.is_empty() && wanted(toplevel))
        .max_by_key(|toplevel| toplevel.focus_serial)
}

/// Protocol part and logical rectangle, as wm cuts it: center is 16:9 at
/// full height (the whole output when narrower), left and right halves.
fn ultrawide(output: OutputMode, part: UltrawidePart) -> (u32, Rect) {
    let half = output.width / 2;
    let center_width = (output.height.saturating_mul(16) / 9).min(output.width);

    let (protocol_part, x, width) = match part {
        UltrawidePart::Center => (PART_CENTER, (output.width - center_width) / 2, center_width),
        UltrawidePart::Left => (PART_LEFT, 0, half),
        UltrawidePart::Right => (PART_RIGHT, half, output.width - half),
    };

    let rect = Rect {
        x: x as i32,
        y: 0,
        width,
        height: output.height,
    };

    (protocol_part, rect)
}

/// Option `size` in buffer pixels; 0x0 (wm config decides) without it.
fn stream_size(option: Option<&str>, logical: Rect, scale: u32) -> (u32, u32) {
    let scale = scale.max(1);
    let native = (
        logical
            .width
            .saturating_mul(scale)
            .div_ceil(SCALE_UNIT)
            .max(1),
        logical
            .height
            .saturating_mul(scale)
            .div_ceil(SCALE_UNIT)
            .max(1),
    );

    match option {
        None => (0, 0),
        Some("native") => native,
        Some("half") => ((native.0 / 2).max(1), (native.1 / 2).max(1)),
        Some("1080p") => fit_inside(native, FHD),
        Some(explicit) => explicit
            .split_once('x')
            .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
            .unwrap_or((0, 0)),
    }
}

/// Scales `size` down (never up) to fit `bound`, keeping the aspect.
fn fit_inside(size: (u32, u32), bound: (u32, u32)) -> (u32, u32) {
    if size.0 <= bound.0 && size.1 <= bound.1 {
        return size;
    }

    let by_width = u64::from(bound.0) * u64::from(size.1) <= u64::from(bound.1) * u64::from(size.0);

    if by_width {
        let height = u64::from(size.1) * u64::from(bound.0) / u64::from(size.0);
        (bound.0, (height as u32).max(1))
    } else {
        let width = u64::from(size.0) * u64::from(bound.1) / u64::from(size.1);
        ((width as u32).max(1), bound.1)
    }
}

/// Shell-style glob: `*` any run, `?` one character, everything else
/// literal. Empty pattern matches any title.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }

    let mut chars = pattern.chars();
    let mut pattern = Vec::new();

    while let Some(ch) = chars.next() {
        pattern.push(if ch == '\\' {
            (chars.next().unwrap_or(ch), true)
        } else {
            (ch, false)
        });
    }

    let text: Vec<char> = text.chars().collect();

    // Greedy match with backtracking to the last star.
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;

    while t < text.len() {
        match pattern.get(p) {
            Some(('*', false)) => {
                star = Some((p, t));
                p += 1;
            }
            Some(('?', false)) => {
                p += 1;
                t += 1;
            }
            Some((literal, _)) if *literal == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((star_p, star_t)) => {
                    p = star_p + 1;
                    t = star_t + 1;
                    star = Some((star_p, star_t + 1));
                }
                None => return false,
            },
        }
    }

    pattern[p..].iter().all(|c| *c == ('*', false))
}
