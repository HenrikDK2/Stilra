//! `hdr on|off|toggle|status`: validate everything first, then switch.

use super::command::{Action, HdrCommand};
use std::{fmt::Write, path::PathBuf};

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
}

/// What the commands act on: the compositor, or a fake in tests.
pub(crate) trait Target {
    fn outputs(&mut self) -> Vec<OutputStatus>;
    /// Runtime override only; nothing is written to disk.
    fn set_hdr(&mut self, name: &str, on: bool) -> Result<(), String>;
    fn clear_override(&mut self, name: &str);
    /// Runtime SDR reference white; nothing is written to disk.
    fn set_white(&mut self, nits: u16) -> Result<(), String>;
    fn config_path(&self) -> Option<PathBuf>;
}

fn line(status: &OutputStatus) -> String {
    let mut text = format!(
        "{}: mode={} white={} nits (source {})",
        status.name,
        if status.hdr { "HDR" } else { "SDR" },
        status.white,
        status.white_source
    );

    match status.peak {
        Some(peak) if status.hdr => {
            let _ = write!(text, " peak={peak} nits");
        }
        _ => text.push_str(" peak=-"),
    }

    if let Some(reason) = &status.incapable {
        let _ = write!(text, " hdr-capable=no ({reason})");
    }

    if status.overridden {
        text.push_str(" override=runtime");
    }

    text
}

fn report(target: &mut impl Target, names: &[String]) -> String {
    target
        .outputs()
        .iter()
        .filter(|status| names.contains(&status.name))
        .map(line)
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
        return Ok(report(target, &names));
    }

    if let Action::White(nits) = command.action {
        target.set_white(nits)?;

        if command.persist {
            persist(target, &names, |text, name| {
                super::persist::set_white(text, name, nits)
            })?;
        }

        return Ok(report(target, &names));
    }

    let wants: Vec<(String, bool, bool)> = chosen
        .iter()
        .map(|status| {
            let on = match command.action {
                Action::On => true,
                Action::Off => false,
                _ => !status.hdr,
            };

            (status.name.clone(), on, on != status.hdr)
        })
        .collect();

    for status in &chosen {
        let on = wants
            .iter()
            .any(|(name, on, _)| *name == status.name && *on);

        if let Some(reason) = status.incapable.as_ref().filter(|_| on) {
            return Err(format!("{} is not HDR-capable: {reason}", status.name));
        }
    }

    for (name, on, change) in &wants {
        if *change {
            target.set_hdr(name, *on)?;
        }
    }

    if command.persist {
        persist(target, &names, |text, name| {
            let on = wants.iter().any(|(held, on, _)| held == name && *on);
            super::persist::set_hdr(text, name, on)
        })?;

        for name in &names {
            target.clear_override(name);
        }
    }

    Ok(report(target, &names))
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
