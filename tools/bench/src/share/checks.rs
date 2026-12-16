//! Correctness checks of a portal stream against real libpipewire consumers.

use super::consumer::{Cast, Consumer};
use super::sandbox::{Output, Sandbox};
use crate::common::Result;
use crate::frame;
use regex_lite::Regex;
use std::fs;
use std::path::Path;

/// pipewiresrc's negotiated src caps in `gst-launch-1.0 -v` output.
const CAPS: &str =
    r"src: caps = video/x-raw, format=\(string\)(\w+),.* width=\(int\)(\d+), height=\(int\)(\d+)";

/// Pixel size wm streams for an output (phase1 `stream-size = auto`: half above 3840 px).
pub fn stream_size(output: (u32, u32)) -> (u32, u32) {
    if output.0 > 3840 {
        (output.0 / 2, output.1 / 2)
    } else {
        output
    }
}

/// pipewiresrc negotiates the stream size in BGRx and pulls the first buffer to EOS.
pub fn gstreamer(sandbox: &mut Sandbox, output: (u32, u32)) -> Result<()> {
    let (width, height) = stream_size(output);
    let pipeline = "-v pipewiresrc fd={fd} target-object={serial} num-buffers=1 \
                    ! video/x-raw ! fakesink";
    let mut program = vec!["gst-launch-1.0".to_owned()];
    program.extend(pipeline.split_whitespace().map(str::to_owned));
    let cast = Cast::open(sandbox, "gst", &program, output, Output::Pipe)?;
    let (text, status) = cast.rest()?;
    fs::write(sandbox.root.join("logs/gst.log"), &text).map_err(|e| e.to_string())?;
    let tail = &text[text.len().saturating_sub(2000)..];

    if status != 0 || !text.contains("Got EOS") {
        return Err(format!("gst-launch failed ({status}):\n{tail}"));
    }

    let caps = Regex::new(CAPS)
        .map_err(|e| e.to_string())?
        .captures(&text)
        .map(|found| {
            (
                found[1].to_owned(),
                found[2].to_owned(),
                found[3].to_owned(),
            )
        });
    let expected = ("BGRx".to_owned(), width.to_string(), height.to_string());

    if caps.as_ref() != Some(&expected) {
        return Err(format!("pipewiresrc caps {caps:?}, expected {expected:?}"));
    }

    println!("  gst pipewiresrc: BGRx {width}x{height}, first buffer, EOS");

    Ok(())
}

/// The consumer's `px` field for stream `probes`, read from wm's own frame dump.
///
/// `scale` maps stream to output pixels; probes sit in flat areas, where wm's box filter keeps
/// the color.
pub fn dump_probes(sandbox: &Sandbox, probes: &[(u32, u32)], scale: u32) -> Result<String> {
    let dump = frame::dump(sandbox.wm_pid, &sandbox.root.join("frame"))?;
    let mut parts = Vec::new();

    for (x, y) in probes {
        let pixel = dump.pixel((x * scale) as usize, (y * scale) as usize)?;
        let hex: String = pixel.iter().map(|byte| format!("{byte:02x}")).collect();
        parts.push(format!("{x},{y}:{hex}"));
    }

    Ok(parts.join(";"))
}

pub fn format_line(width: u32, height: u32, dmabuf: bool) -> String {
    let modifier = if dmabuf { "0x0" } else { "none" };

    format!("format {width}x{height} fmt=BGRx modifier={modifier}")
}

fn rects(text: &str) -> Result<Vec<[u32; 4]>> {
    text.split(';')
        .map(|rect| {
            let numbers: Vec<u32> = rect.split(',').filter_map(|n| n.parse().ok()).collect();

            numbers.try_into().map_err(|_| format!("bad rect {rect:?}"))
        })
        .collect()
}

/// Format, full first frame, then a frame showing a new window, pixels as in wm.
///
/// `dmabuf`: the consumer offers a DmaBuf pod first (OBS-style); wm-portal fixates LINEAR and
/// hands out udmabuf slots, which the consumer maps itself.
pub fn consumer(
    sandbox: &mut Sandbox,
    binary: &Path,
    output: (u32, u32),
    dmabuf: bool,
) -> Result<()> {
    let (width, height) = stream_size(output);
    let probes = [(5, 5), (width / 2, height / 2), (width - 5, height - 5)];
    let scale = output.0 / width;
    let mut consumer = Consumer::start(sandbox, binary, output, &probes, dmabuf)?;
    let memory = if dmabuf { "DmaBuf" } else { "MemFd" };

    let format = consumer.expect("format")?;
    let expected = format_line(width, height, dmabuf);

    if format != expected {
        return Err(format!("{format:?}, expected {expected:?}"));
    }

    let first = consumer.frame()?;
    let full = format!("0,0,{width},{height}");
    let field = |frame: &std::collections::BTreeMap<String, String>, key: &str| {
        frame.get(key).cloned().unwrap_or_default()
    };

    // The buffers themselves must be the negotiated kind: a DmaBuf offer answered with
    // MemFd buffers is a failure, never a silent pass (no udmabuf is reported in `main`).
    if field(&first, "mem") != memory {
        return Err(format!(
            "buffers are {:?}, expected {memory}: {first:?}",
            field(&first, "mem")
        ));
    }

    if field(&first, "crop") != full
        || field(&first, "damage") != "1"
        || field(&first, "rects") != full
    {
        return Err(format!("first frame {first:?}"));
    }

    let wanted = dump_probes(sandbox, &probes, scale)?;

    if field(&first, "px") != wanted {
        return Err(format!(
            "first frame px {:?}, dump {wanted:?}",
            field(&first, "px")
        ));
    }

    println!(
        "  consumer first frame: {width}x{height} BGRx {memory}, full damage, pixels match dump"
    );

    // A gray window maps: the stream shows it, with damage inside the output.
    sandbox.client("128")?;
    let mut frame = consumer.frame()?;

    while field(&frame, "px") == field(&first, "px") {
        frame = consumer.frame()?;
    }

    let wanted = dump_probes(sandbox, &probes, scale)?;

    if field(&frame, "px") != wanted {
        return Err(format!(
            "mapped frame px {:?}, dump {wanted:?}",
            field(&frame, "px")
        ));
    }

    let inside = |[x, y, w, h]: [u32; 4]| w > 0 && h > 0 && x + w <= width && y + h <= height;
    let damage = rects(&field(&frame, "rects"))?;

    if field(&frame, "mem") != memory
        || field(&frame, "crop") != full
        || damage.is_empty()
        || !damage.iter().copied().all(inside)
    {
        return Err(format!("damage or buffers implausible: {frame:?}"));
    }

    let seq = |frame: &std::collections::BTreeMap<String, String>| -> Result<u64> {
        field(frame, "seq")
            .parse()
            .map_err(|_| format!("bad seq {frame:?}"))
    };

    if seq(&frame)? <= seq(&first)? {
        return Err(format!(
            "frame seq did not advance: {first:?} then {frame:?}"
        ));
    }

    // The known change: every probe whose pixel changed must sit inside a damage rect.
    let before = field(&first, "px");
    let after = field(&frame, "px");
    let mut changed = 0;

    for (old, new) in before.split(';').zip(after.split(';')) {
        let point = new
            .split_once(':')
            .map(|(point, _)| point)
            .unwrap_or_default();
        let at: Vec<u32> = point.split(',').filter_map(|n| n.parse().ok()).collect();

        if old == new || at.len() != 2 {
            continue;
        }

        changed += 1;
        let covered = damage
            .iter()
            .any(|[x, y, w, h]| (*x..x + w).contains(&at[0]) && (*y..y + h).contains(&at[1]));

        if !covered {
            return Err(format!("pixel {point} changed outside damage {damage:?}"));
        }
    }

    if changed == 0 {
        return Err(format!("no probe changed between {before:?} and {after:?}"));
    }

    println!(
        "  consumer after map: seq={} damage={} rects={}",
        field(&frame, "seq"),
        field(&frame, "damage"),
        field(&frame, "rects")
    );

    consumer.stop()
}
