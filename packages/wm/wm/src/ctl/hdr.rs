//! `hdr on|off|toggle|status`: validate everything first, then switch.

use super::command::{Action, HdrCommand};
use crate::backend::kms::plan::MetadataMode;
use std::{fmt::Write, path::PathBuf};
use wm_core::config::HdrMode;

#[derive(Clone)]
pub(crate) struct OutputStatus {
    pub name: String,
    pub hdr: bool,
    /// Why the output cannot enter HDR; `None` when it can.
    pub incapable: Option<String>,
    pub white: u16,
    pub white_source: &'static str,
    pub peak: Option<f32>,
    /// A runtime switch is in force over config and EDID.
    pub overridden: bool,
    /// `hdr` mode in force; `None` follows the display's EDID.
    pub mode: Option<HdrMode>,
    /// Under `auto`: why the output signals what it does.
    pub reason: Option<String>,
    /// SDR gamut in force on an HDR output: `native` or `srgb (reason)`.
    pub gamut: Option<String>,
    /// Raw EDID desired maximum frame-average luminance behind an `edid` white.
    pub frame_average: Option<f64>,
    /// `status --verbose` lines, one fact each.
    pub details: Vec<String>,
}

/// What the commands act on: the compositor, or a fake in tests.
pub(crate) trait Target {
    fn outputs(&mut self) -> Vec<OutputStatus>;
    /// The complete diagnostics text of the active output.
    fn report(&mut self) -> String;
    /// Runtime mode only; nothing is written to disk.
    fn set_mode(&mut self, name: &str, mode: HdrMode) -> Result<(), String>;
    fn clear_override(&mut self, name: &str);
    /// Runtime SDR reference white; nothing is written to disk.
    /// Returns a note on the MaxFALL metadata.
    fn set_white(&mut self, nits: u16) -> Result<String, String>;
    /// Runtime SDR gamut; nothing is written to disk.
    fn set_gamut(&mut self, gamut: wm_core::config::SdrGamut) -> Result<(), String>;
    /// Runtime InfoFrame variant; nothing is written to disk, never a modeset.
    fn set_metadata(&mut self, mode: MetadataMode) -> Result<String, String>;
    fn config_path(&self) -> Option<PathBuf>;
    /// Identity of the monitor on output `name`, for its state file.
    fn monitor_id(&mut self, name: &str) -> stilra_display::MonitorId;
}

/// `--persist` of white or gamut: the per-monitor state file, never the config.
fn remember(
    target: &mut impl Target,
    names: &[String],
    change: impl Fn(&mut stilra_display::MonitorState),
) -> Result<String, String> {
    let mut written = Vec::new();

    for name in names {
        let id = target.monitor_id(name);
        let path = super::persist::update(&id, &change)?;
        written.push(format!("{name}: state {}", path.display()));
    }

    Ok(written.join("\n"))
}

fn line(status: &OutputStatus) -> String {
    let mut text = if status.hdr {
        let raw = status
            .frame_average
            .filter(|raw| status.white_source == "edid" && raw.round() as u16 != status.white)
            .map_or(String::new(), |raw| format!(", raw {raw:.0} clamped"));

        format!(
            "{}: mode=HDR white={} nits (source {}{raw})",
            status.name, status.white, status.white_source
        )
    } else {
        // The panel's own OSD sets SDR brightness; `white` is what HDR would use.
        format!(
            "{}: mode=SDR white=panel (OSD) hdr-white={} nits (source {})",
            status.name, status.white, status.white_source
        )
    };

    match status.peak {
        Some(peak) if status.hdr => {
            let _ = write!(text, " peak={peak} nits");
        }
        _ => text.push_str(" peak=-"),
    }

    if let Some(gamut) = status.gamut.as_ref().filter(|_| status.hdr) {
        let _ = write!(text, " gamut={gamut}");
    }

    if let Some(reason) = &status.incapable {
        let _ = write!(text, " hdr-capable=no ({reason})");
    }

    if status.overridden {
        text.push_str(" override=runtime");
    }

    match (status.mode, &status.reason) {
        (Some(HdrMode::Auto), Some(reason)) => {
            let _ = write!(
                text,
                " hdr-mode=auto: {} ({reason})",
                if status.hdr { "hdr" } else { "sdr" }
            );
        }
        (Some(mode), _) => {
            let _ = write!(text, " hdr-mode={}", mode.name());
        }
        (None, _) => text.push_str(" hdr-mode=default (display capabilities)"),
    }

    text
}

fn report(target: &mut impl Target, names: &[String], verbose: bool) -> String {
    target
        .outputs()
        .iter()
        .filter(|status| names.contains(&status.name))
        .map(|status| {
            let mut text = line(status);

            if verbose {
                for detail in &status.details {
                    let _ = write!(text, "\n  {detail}");
                }
            }

            text
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn handle(target: &mut impl Target, command: &HdrCommand) -> Result<String, String> {
    let all = target.outputs();

    let chosen: Vec<&OutputStatus> = match &command.output {
        Some(name) => vec![
            all.iter()
                .find(|status| status.name == *name)
                .ok_or_else(|| {
                    let known: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
                    format!("unknown output {name}; outputs: {}", known.join(", "))
                })?,
        ],
        None => all.iter().collect(),
    };

    let names: Vec<String> = chosen.iter().map(|status| status.name.clone()).collect();

    if command.action == Action::Status {
        return Ok(report(target, &names, command.verbose));
    }

    if command.action == Action::Report {
        return Ok(target.report());
    }

    if let Action::White(nits) = command.action {
        let note = target.set_white(nits)?;

        let saved = if command.persist {
            Some(remember(target, &names, |state| state.white = Some(nits))?)
        } else {
            None
        };

        let mut text = report(target, &names, command.verbose);

        if let Some(saved) = saved {
            text.push('\n');
            text.push_str(&saved);
        }

        if target.outputs().iter().any(|status| status.hdr) {
            text.push('\n');
            text.push_str(&note);
        }

        return Ok(text);
    }

    if let Action::Metadata(mode) = command.action {
        let note = target.set_metadata(mode)?;
        let mut text = report(target, &names, command.verbose);
        text.push('\n');
        text.push_str(&note);

        return Ok(text);
    }

    if let Action::Gamut(gamut) = command.action {
        target.set_gamut(gamut)?;

        let saved = if command.persist {
            let value = if gamut == wm_core::config::SdrGamut::Native {
                "native"
            } else {
                "srgb"
            };

            Some(remember(target, &names, |state| {
                state.gamut = Some(value.to_owned());
            })?)
        } else {
            None
        };
        let mut text = report(target, &names, command.verbose);

        if let Some(saved) = saved {
            text.push('\n');
            text.push_str(&saved);
        }

        return Ok(text);
    }

    switch(target, command, &chosen, &names)
}

/// `on|auto|off|toggle`: validates every output, then sets the modes.
fn switch(
    target: &mut impl Target,
    command: &HdrCommand,
    chosen: &[&OutputStatus],
    names: &[String],
) -> Result<String, String> {
    let wants: Vec<(String, HdrMode)> = chosen
        .iter()
        .map(|status| {
            let mode = match command.action {
                Action::On => HdrMode::On,
                Action::Auto => HdrMode::Auto,
                Action::Off => HdrMode::Off,
                _ if status.hdr => HdrMode::Off,
                _ => HdrMode::On,
            };

            (status.name.clone(), mode)
        })
        .collect();

    for status in chosen {
        let on = wants
            .iter()
            .any(|(name, mode)| *name == status.name && *mode == HdrMode::On);

        if let Some(reason) = status.incapable.as_ref().filter(|_| on) {
            return Err(format!("{} is not HDR-capable: {reason}", status.name));
        }
    }

    for (name, mode) in &wants {
        target.set_mode(name, *mode)?;
    }

    if command.persist {
        persist(target, names, |text, name| {
            let mode = wants
                .iter()
                .find(|(held, _)| held == name)
                .map_or(HdrMode::Off, |(_, mode)| *mode);
            super::persist::set_hdr(text, name, mode)
        })?;

        for name in names {
            target.clear_override(name);
        }
    }

    Ok(report(target, names, command.verbose))
}

fn persist(
    target: &mut impl Target,
    names: &[String],
    write: impl Fn(&str, &str) -> String,
) -> Result<(), String> {
    let path = target.config_path().ok_or("no config file to persist to")?;
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();

    for name in names {
        text = write(&text, name);
    }

    let temporary = path.with_extension("stilra-tmp");
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|error| format!("{}: {error}", path.display()))?;

    Ok(())
}
