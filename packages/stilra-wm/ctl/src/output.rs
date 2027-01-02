//! `output`: lists the monitors and changes one of them.
//!
//! Request: `output [status [MONITOR]]`, `output on|off|primary MONITOR [--persist]` or
//! `output scale|position|mode VALUE MONITOR [--persist]`. MONITOR is a connector or make,
//! model and serial; it may have spaces, so it comes last.

use super::Refusal;
use std::{fmt::Write, path::PathBuf};
use wm_settings::config::NamedOutput;

pub const USAGE: &str = "usage: output status [MONITOR]\n\
    output on|off|primary MONITOR [--persist]\n\
    output scale|position|mode VALUE MONITOR [--persist]";

/// One monitor, as `output status` shows it.
#[derive(Clone, Debug, Default)]
pub struct MonitorStatus {
    pub id: u32,
    /// Connector such as `DP-1`.
    pub name: String,
    /// Make, model and serial; empty without EDID.
    pub description: String,
    /// `None` while the monitor is off.
    pub shown: Option<Shown>,
    /// Config block that decides about the monitor.
    pub block: String,
}

/// What a monitor that is on shows.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub size: (i32, i32),
    pub refresh_mhz: i32,
    pub scale: String,
    /// Top-left corner in logical pixels.
    pub position: (i32, i32),
    pub number: usize,
    /// Number of the workspace on it.
    pub workspace: usize,
    pub primary: bool,
}

/// What the commands act on: the compositor, or a fake in tests.
pub trait Monitors {
    /// Every connected monitor by number, then the ones that are off.
    fn monitors(&self) -> Vec<MonitorStatus>;
    /// Changes the running session only.
    fn change_monitor(&mut self, id: u32, change: NamedOutput) -> Result<(), String>;
    /// Config blocks that say `primary = yes`.
    fn primary_blocks(&self) -> Vec<String>;
    fn settings_path(&self) -> Option<PathBuf>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Key and value of the `output` block; `None` shows the status.
    setting: Option<(&'static str, String)>,
    monitor: String,
    persist: bool,
}

/// Parses the words after `output`.
pub fn parse(words: &str) -> Result<Command, Refusal> {
    let mut words: Vec<_> = words.split_whitespace().collect();
    let persist = words.last() == Some(&"--persist");

    if persist {
        words.pop();
    }

    let mut words = words.into_iter();
    let action = words.next().unwrap_or("status");
    let mut value = || words.next().map(str::to_owned).ok_or(USAGE);
    let setting = match action {
        "status" => None,
        "on" => Some(("enabled", "yes".to_owned())),
        "off" => Some(("enabled", "no".to_owned())),
        "primary" => Some(("primary", "yes".to_owned())),
        "scale" => Some(("scale", value()?)),
        "position" => Some(("position", value()?)),
        "mode" => Some(("mode", value()?)),
        _ => return Err(USAGE.into()),
    };
    let monitor = words.collect::<Vec<_>>().join(" ");
    let monitor = monitor.trim_matches('"').to_owned();

    if setting.is_none() && persist || setting.is_some() && monitor.is_empty() {
        return Err(USAGE.into());
    }

    Ok(Command {
        setting,
        monitor,
        persist,
    })
}

pub fn handle(target: &mut impl Monitors, command: &Command) -> Result<String, Refusal> {
    let all = target.monitors();

    if command.setting.is_none() && command.monitor.is_empty() {
        return Ok(all.iter().map(line).collect::<Vec<_>>().join("\n"));
    }

    let monitor = all
        .iter()
        .find(|monitor| monitor.name == command.monitor)
        .or_else(|| all.iter().find(|m| m.description == command.monitor))
        .ok_or_else(|| {
            let known: Vec<_> = all.iter().map(|monitor| monitor.name.as_str()).collect();
            format!(
                "unknown monitor {}; monitors: {}",
                command.monitor,
                known.join(", ")
            )
        })?;

    if let Some((key, value)) = &command.setting {
        set(target, &all, monitor, (key, value), command.persist)?;
    }

    let changed = target.monitors().into_iter().find(|m| m.id == monitor.id);

    Ok(line(changed.as_ref().unwrap_or(monitor)))
}

fn set(
    target: &mut impl Monitors,
    all: &[MonitorStatus],
    monitor: &MonitorStatus,
    (key, value): (&str, &str),
    persist: bool,
) -> Result<(), Refusal> {
    let change = NamedOutput::from_setting(key, value)
        .map_err(|problem| format!("{} Expected: {}.", problem.message, problem.expected))?;
    let others_off = all
        .iter()
        .all(|other| other.id == monitor.id || other.shown.is_none());

    if change.enabled == Some(false) && others_off {
        return Err(format!("{} is the only monitor that is on", monitor.name).into());
    }

    target.change_monitor(monitor.id, change)?;

    if persist {
        save(target, monitor, key, value).map_err(|error| {
            format!(
                "{} {key} {value} applied live but not saved. Reload may revert it. {error}",
                monitor.name
            )
        })?;
    }

    Ok(())
}

fn save(
    target: &impl Monitors,
    monitor: &MonitorStatus,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let path = target
        .settings_path()
        .ok_or("no config file to persist to")?;
    let others = if key == "primary" {
        target.primary_blocks()
    } else {
        Vec::new()
    };
    let mut values: Vec<_> = others
        .iter()
        .filter(|block| **block != monitor.block)
        .map(|block| (block.as_str(), "no"))
        .collect();
    values.push((&monitor.block, value));

    stilra_config::edit_outputs(&path, key, &values)
        .map(drop)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn line(monitor: &MonitorStatus) -> String {
    let mut text = format!("{}:", monitor.name);

    if !monitor.description.is_empty() {
        write!(text, " \"{}\"", monitor.description).expect("write to string");
    }

    let Some(shown) = &monitor.shown else {
        text.push_str(" off");
        return text;
    };
    let (width, height) = shown.size;
    let (x, y) = shown.position;
    write!(
        text,
        " number={} workspace={} mode={width}x{height}@{} scale={} position={x},{y}",
        shown.number,
        shown.workspace,
        hertz(shown.refresh_mhz),
        shown.scale,
    )
    .expect("write to string");

    if shown.primary {
        text.push_str(" primary");
    }

    text
}

/// `59.94` for 59940 mHz, `60` for 60000: as the `mode` setting takes it.
fn hertz(mhz: i32) -> String {
    let text = format!("{}.{:03}", mhz / 1000, mhz.rem_euclid(1000));

    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests;
