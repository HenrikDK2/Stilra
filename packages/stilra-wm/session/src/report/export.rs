//! Reconstruct report fields from approved values. A trusted filename says
//! nothing about the free text, credentials, paths or titles in its contents.

use std::{
    fmt::Write,
    io::{BufRead, BufReader, Read},
    path::Path,
};

pub(super) fn config(path: &Path) -> Option<String> {
    let file = stilra_sys::fs::open_regular(path).ok()?;
    let mut out = String::from("# Selected display and desktop switches only\n");
    for line in BufReader::new(file.take(1 << 20))
        .lines()
        .map_while(Result::ok)
    {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let pair = (key.trim(), value.trim());
        if let (
            key @ ("animations" | "panel" | "wallpaper" | "notifications" | "allow-tearing"),
            value @ ("on" | "off"),
        )
        | (key @ ("focus-follows-mouse" | "workspace-swipe"), value @ ("yes" | "no")) = pair
        {
            let _ = writeln!(out, "{key} = {value}");
        }
    }
    Some(out)
}

pub(super) fn build(text: &str) -> String {
    let field = |key| {
        text.split_ascii_whitespace()
            .find_map(|word| word.strip_prefix(key))
            .map(|value| value.trim_matches('"'))
    };
    let version = field("version=")
        .filter(|v| {
            v.split('.').count() == 3
                && v.split('.')
                    .all(|part| part.len() <= 5 && part.parse::<u16>().is_ok())
        })
        .unwrap_or("unknown");
    let commit = field("commit=")
        .filter(|id| id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or("unknown");
    format!("version={version} commit={commit}")
}

pub(super) fn live(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().take(128) {
        let mut words = line.split_ascii_whitespace();
        match (words.next(), words.next()) {
            (Some("renderer:"), Some(renderer @ ("vulkan" | "software"))) => {
                let _ = writeln!(out, "renderer: {renderer}");
            }
            (Some("shm"), Some("import:")) => {
                if let Some(mode @ ("copy" | "udmabuf-buffer")) = words.next() {
                    let _ = writeln!(out, "shm import: {mode}");
                }
            }
            (Some("monitor:"), Some(_)) => {
                if let Some((width, height)) = words.next().and_then(|v| v.split_once('x'))
                    && let (Ok(w), Ok(h)) = (width.parse::<u16>(), height.parse::<u16>())
                {
                    let _ = write!(out, "monitor: {w}x{h}");
                    if words.next() == Some("@")
                        && let Some(hz) = words.next().and_then(|v| v.parse::<f32>().ok())
                        && (0.0..=2000.0).contains(&hz)
                    {
                        let _ = write!(out, " @ {hz:.3} Hz");
                        if words.next() == Some("Hz,")
                            && words.next() == Some("scale")
                            && let Some(scale) = words.next().and_then(|v| v.parse::<f32>().ok())
                            && (0.0..=16.0).contains(&scale)
                        {
                            let _ = write!(out, ", scale {scale:.3}");
                        }
                    }
                    out.push('\n');
                }
            }
            (Some("hdr:"), Some("reference")) if words.next() == Some("white") => {
                if let Some(white) = words.next().and_then(|v| v.parse::<u16>().ok()) {
                    let _ = writeln!(out, "hdr: reference white {white} nits");
                }
            }
            _ => {}
        }
    }
    out
}

fn component(name: &str) -> bool {
    matches!(
        name,
        "wm" | "stilra-session"
            | "panel"
            | "wallpaper"
            | "lock"
            | "files"
            | "osd"
            | "screenshot"
            | "wm-portal"
            | "stilra-notify"
            | "stilra-greeter"
            | "stilra-polkit"
            | "image-viewer"
            | "task-manager"
            | "seek"
            | "stilra-seek"
            | "stilra-task-manager"
            | "stilra-notifications-daemon"
            | "stilra-screenshot-editor"
            | "wm-portal-picker"
            // App logs under apps/ take the binary name.
            | "stilra-wm"
            | "stilra-panel"
            | "stilra-wallpaper"
            | "stilra-lock"
            | "stilra-files"
            | "stilra-osd"
            | "stilra-screenshot"
            | "stilra-portal"
            | "stilra-image-viewer"
    )
}

fn numbered(name: &str) -> bool {
    name.rsplit_once('-').is_some_and(|(source, id)| {
        id.parse::<u32>().is_ok() && component(source.strip_suffix("-wrapped").unwrap_or(source))
    })
}

pub(super) fn log_name(name: &str) -> bool {
    let Some((stem, suffix)) = name.split_once(".log") else {
        return false;
    };
    if !matches!(suffix, "" | ".1" | ".2") {
        return false;
    }
    if let Some(crash) = stem.strip_prefix("crash-") {
        let mut parts = crash.rsplitn(3, '-');
        return parts.next().is_some_and(|id| id.parse::<u32>().is_ok())
            && parts
                .next()
                .is_some_and(|stamp| stamp.parse::<u128>().is_ok())
            && parts.next().is_some_and(component);
    }
    component(stem)
}

fn memory_checkpoint(name: &str) -> bool {
    name.strip_prefix("memory-stats-")
        .and_then(|name| name.strip_suffix(".json"))
        .and_then(|digits| digits.parse::<u64>().ok().map(|id| (digits, id)))
        .is_some_and(|(digits, id)| digits == id.to_string())
}

/// Explicit profile attachments retain native formats for offline analysis.
/// Exclude unrelated files even if the recording directory also holds logs.
pub(super) fn attachment(name: &str, segments: bool) -> bool {
    if segments {
        return matches!(name, "index.json" | "pruned.json")
            || name
                .strip_prefix("seg-")
                .and_then(|s| s.strip_suffix(".seg"))
                .is_some_and(|s| s.parse::<u64>().is_ok());
    }
    if matches!(
        name,
        "capture.json"
            | "session.json"
            | "session.recording.json"
            | "frames.jsonl"
            | "samples.jsonl"
            | "gpu-state.jsonl"
            | "profiler.samples.jsonl"
            | "memory.snapshot.json"
            | "stress.phases.json"
            | "memory-diagnostics.json"
            | "memory-diagnostics.md"
            | "surfaces.identity.json"
            | "profiler.json"
            | "perf.data"
            | "perf-offcpu.data"
            | "perf-status.json"
            | "perf-hot.txt"
            | "report.md"
            | "stacks.md"
            | "report.json"
            | "report-stage.json"
            | "report.txt"
            | "segment.trace.json"
            | "trace.json"
    ) || memory_checkpoint(name)
    {
        return true;
    }
    let Some((source, kind)) = name.trim_start_matches('.').split_once('.') else {
        return false;
    };
    match kind {
        "heap.json" | "trace.json" | "cpu.json" | "wakeups.json" | "opt.json" => {
            component(source) || numbered(source)
        }
        "evidence.json" => {
            matches!(
                source,
                "collector" | "frames" | "gpu" | "services" | "stacks"
            ) || source
                .rsplit_once('-')
                .is_some_and(|(owner, stamp)| numbered(owner) && stamp.parse::<u64>().is_ok())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::attachment;

    #[test]
    fn diagnostic_evidence_names_are_fixed_or_canonical_numeric_checkpoints() {
        for name in [
            "report-stage.json",
            "stress.phases.json",
            "memory-diagnostics.json",
            "memory-diagnostics.md",
            "memory-stats-0.json",
            "memory-stats-18446744073709551615.json",
        ] {
            assert!(attachment(name, false), "{name}");
            assert!(!attachment(name, true), "{name}");
        }
        for name in [
            "../report-stage.json",
            ".report-stage.json",
            "report-stage.json.bak",
            "memory-stats-.json",
            "memory-stats-01.json",
            "memory-stats-+1.json",
            "memory-stats--1.json",
            "memory-stats-18446744073709551616.json",
            "../memory-stats-1.json",
            ".memory-stats-1.json",
            "memory-stats-1.json.bak",
            "memory-stats-1/2.json",
            "stress.phases.json.bak",
        ] {
            assert!(!attachment(name, false), "{name}");
        }
    }
}
