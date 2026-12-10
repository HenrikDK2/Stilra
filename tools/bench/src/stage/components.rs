//! Interaction frames of the installed editor, power menu, lock screen and wallpaper clients
//! (port of desktop_component_frames.py and desktop_wallpaper.py).

use super::kids::{wait_exit, which};
use super::launch::{Io, Opts};
use super::lines::Kid;
use super::pointer::PointerClient;
use super::resources::counters;
use super::session::{Session, WARMUP};
use super::trace::clock_ns;
use super::{Ctx, Results};
use crate::common::Result;
use regex_lite::Regex;
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

const OBJECT: &str = r"[#@]";
const SURFACE_ROLE: &str = r"\.(?:get_layer_surface|get_xdg_surface)\(.*?wl_surface[#@](\d+)";
pub const STAMP: &str = r"^\[\s*([\d.]+)\]";
const PROTOCOL: &str = r"(?:^|\])\s*(?:<-|->) \w+[#@]\d+\.";
const CONFIGURE: &str = r"\.ack_configure\(";
const KEYBOARD_ENTER: &str = r"wl_keyboard[#@]\d+\.enter(?:,\s*)?\(";
const LEFT_RELEASE: &str = r"wl_pointer[#@]\d+\.button(?:,\s*)?\(.*?,\s*272,\s*0\)";
const RECENT_LINES: usize = 12;
const PUBLISH_POLL: Duration = Duration::from_micros(50);
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
const CROP_SIZE: (u32, u32) = (460, 250);

pub fn regex(pattern: &str) -> Result<Regex> {
    Regex::new(pattern).map_err(|e| format!("{pattern}: {e}"))
}

pub fn finish(session: &mut Session, ctx: &mut Ctx) -> Result<()> {
    session
        .finish(ctx)
        .map(drop)
        .map_err(|e| format!("{e}\n{}", session.log_tail()))
}

pub fn dropped(samples: Vec<f64>) -> Vec<f64> {
    samples.into_iter().skip(WARMUP).collect()
}

/// Microseconds-scale timestamp (as ns) of a Wayland debug line: `[ 12.345678]`.
fn stamp_ns(line: &str, stamp: &Regex) -> Option<f64> {
    let text = stamp.captures(line)?.get(1)?.as_str();

    text.parse::<f64>().ok().map(|value| value * 1e6)
}

/// A Wayland client run with `WAYLAND_DEBUG=client`, read through its protocol log.
struct ClientFrames {
    client: Kid,
    recent: VecDeque<String>,
    focused: bool,
    pending: Option<f64>,
    surface: String,
    timeout: Duration,
    stamp: Regex,
    protocol: Regex,
    enter: Regex,
}

impl ClientFrames {
    fn start(session: &mut Session, ctx: &Ctx, program: &str, args: &[&str]) -> Result<Self> {
        let path = session.bench.with_file_name(program);
        let pictures = session.path.join("Pictures").display().to_string();
        let env = [
            ("WAYLAND_DEBUG".to_owned(), "client".to_owned()),
            ("XDG_PICTURES_DIR".to_owned(), pictures),
        ];
        let client = session.spawn(&path, args, &env, [Io::Null, Io::Pipe, Io::Merge])?;
        let mut frames = ClientFrames {
            client,
            recent: VecDeque::new(),
            focused: false,
            pending: None,
            surface: String::new(),
            timeout: ctx.timeout,
            stamp: regex(STAMP)?,
            protocol: regex(PROTOCOL)?,
            enter: regex(KEYBOARD_ENTER)?,
        };

        let (_, surface) = frames.wait(SURFACE_ROLE, false)?;
        frames.surface = format!("wl_surface{OBJECT}{}", surface.unwrap_or_default());

        Ok(frames)
    }

    /// Next protocol line matching `pattern`: its timestamp (ns) and first group.
    fn wait(&mut self, pattern: &str, timed: bool) -> Result<(f64, Option<String>)> {
        let wanted = regex(pattern)?;
        let end = Instant::now() + self.timeout;

        while let Some(left) = end.checked_duration_since(Instant::now()) {
            let Ok(line) = self.client.receive(None, left) else {
                break;
            };

            if self.recent.len() == RECENT_LINES {
                self.recent.pop_front();
            }

            self.recent.push_back(line.clone());

            // The backend prints the stamp and message in separate writes.
            if let Some(ns) = stamp_ns(&line, &self.stamp) {
                self.pending = Some(ns.round());
            }

            if !self.protocol.is_match(&line) {
                continue;
            }

            let stamp = self.pending.take();
            self.focused |= self.enter.is_match(&line);

            if let Some(found) = wanted.captures(&line) {
                if timed && stamp.is_none() {
                    return Err(format!(
                        "{}: missing Wayland timestamp: {line}",
                        self.client.name
                    ));
                }

                let group = found.get(1).map(|g| g.as_str().to_owned());

                return Ok((stamp.unwrap_or(0.0), group));
            }
        }

        let recent: Vec<&str> = self.recent.iter().map(String::as_str).collect();

        Err(format!(
            "timed out: {}: missing {pattern}\n{}",
            self.client.name,
            recent.join("\n")
        ))
    }

    fn paint(&mut self, event: &str) -> Result<f64> {
        let (start, _) = self.wait(event, true)?;
        let (end, _) = self.wait(&format!(r"{}\.commit\(", self.surface), true)?;

        Ok(end - start)
    }

    fn mapped(&mut self) -> Result<f64> {
        let paint = self.paint(CONFIGURE)?;

        if !self.focused {
            self.wait(KEYBOARD_ENTER, false)?;
        }

        Ok(paint)
    }

    fn exited(&mut self) -> Result<()> {
        let status = wait_exit(&mut self.client, self.timeout)?;

        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("{} failed", self.client.name))
    }
}

fn drag(pointer: &mut PointerClient, start: (i64, i64), end: (i64, i64)) -> Result<()> {
    pointer.command(&format!("move {} {}", start.0, start.1))?;
    pointer.command("button left down")?;
    pointer.command(&format!("move {} {}", end.0, end.1))?;
    pointer.command("button left up")?;

    Ok(())
}

/// First `.png` file name in `folder` within `timeout`.
fn published(folder: &Path, timeout: Duration) -> Option<String> {
    let end = Instant::now() + timeout;

    while Instant::now() < end {
        let names = fs::read_dir(folder).into_iter().flatten().flatten();

        for entry in names {
            let name = entry.file_name().to_string_lossy().into_owned();

            if name.ends_with(".png") {
                return Some(name);
            }
        }

        sleep(PUBLISH_POLL);
    }

    None
}

fn check_png(path: &Path) -> Result<()> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let header = data.get(..24).ok_or("short PNG")?;

    if &header[..16] != PNG_SIGNATURE {
        return Err(format!("{}: missing PNG header", path.display()));
    }

    let side = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };

    if (side(16), side(20)) != CROP_SIZE {
        return Err(format!(
            "{}: crop size differs from the pointer selection",
            path.display()
        ));
    }

    Ok(())
}

pub fn editor_frames(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (mut opening, mut annotation, mut save) = (Vec::new(), Vec::new(), Vec::new());
    let mut session = Session::start(ctx, Opts::new(0))?;
    let mut pointer = PointerClient::start(&mut session, ctx.timeout)?;
    let folder = session.path.join("Pictures/Screenshots");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;

    for _ in 0..count + WARMUP {
        let mut editor = ClientFrames::start(&mut session, ctx, "screenshot", &[])?;
        opening.push(editor.mapped()?);
        drag(&mut pointer, (230, 230), (690, 480))?;
        editor.paint(LEFT_RELEASE)?;
        pointer.command("move 338 504")?;
        pointer.command("button left down")?;
        pointer.command("button left up")?;
        editor.paint(LEFT_RELEASE)?;
        drag(&mut pointer, (265, 266), (337, 319))?;
        annotation.push(editor.paint(LEFT_RELEASE)?);
        let start = session.send("Ctrl+s")?;
        let saved = published(&folder, ctx.timeout);
        save.push((clock_ns()? - start) as f64);
        let saved = saved.ok_or("screenshot editor did not publish the annotated PNG")?;
        editor.exited()?;
        let path = folder.join(saved);
        check_png(&path)?;
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }

    finish(&mut session, ctx)?;

    Ok(vec![
        ("Editor configure to commit".into(), dropped(opening)),
        ("Editor annotate to commit".into(), dropped(annotation)),
        ("Editor save to publish".into(), dropped(save)),
    ])
}

pub fn osd_frames(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (mut show, mut hide) = (Vec::new(), Vec::new());
    let mut session = Session::start(ctx, Opts::new(0))?;

    for _ in 0..count + WARMUP {
        let mut client = ClientFrames::start(&mut session, ctx, "osd", &["power"])?;
        show.push(client.mapped()?);
        let start = session.send("Escape")?;
        client.exited()?;
        hide.push((clock_ns()? - start) as f64);
    }

    finish(&mut session, ctx)?;

    Ok(vec![
        ("Power menu show commit".into(), dropped(show)),
        ("Power menu hide".into(), dropped(hide)),
    ])
}

pub fn lock_frames(ctx: &mut Ctx, count: usize) -> Result<Results> {
    let (mut latency, mut cpu) = (Vec::new(), Vec::new());
    let mut session = Session::start(ctx, Opts::new(0))?;
    let image = super::wallpaper::image(ctx, &session.path)?;
    let helper = which("true").ok_or("true not found on PATH")?;
    let env = [
        ("LOCK_WALLPAPER".to_owned(), image.display().to_string()),
        ("LOCK_HELPER".to_owned(), helper.display().to_string()),
    ];
    let program = session.bench.with_file_name("lock");
    let no_args: [&str; 0] = [];

    for _ in 0..count + WARMUP {
        let start = clock_ns()?;
        let mut client = session.spawn(&program, &no_args, &env, [Io::Null, Io::Pipe, Io::Log])?;
        client.receive(Some("drawn"), ctx.timeout)?;
        latency.push((clock_ns()? - start) as f64);
        cpu.push(counters(client.pid())?.cpu_ns);
        session.send("a")?;
        session.send("Return")?;

        if !wait_exit(&mut client, ctx.timeout)?.success() {
            return Err("lock failed to unlock".into());
        }
    }

    finish(&mut session, ctx)?;
    let total: i64 = cpu.iter().skip(WARMUP).sum();

    Ok(vec![
        ("Lock launch to drawn".into(), dropped(latency)),
        (
            "Lock startup CPU/event".into(),
            vec![(total / count as i64) as f64],
        ),
    ])
}
