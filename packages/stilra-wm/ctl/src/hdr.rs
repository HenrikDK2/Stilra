//! `hdr on|off|toggle|status`: validate everything first, then switch.

use super::{
    Refusal,
    command::{Action, HdrCommand},
};
use std::{fmt::Write, path::PathBuf};
use wm_core::config::HdrMode;

#[derive(Clone)]
pub struct OutputStatus {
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
}

/// What the commands act on: the compositor, or a fake in tests.
pub trait Target {
    fn outputs(&mut self) -> Vec<OutputStatus>;
    /// The complete diagnostics text of the active output.
    fn report(&mut self) -> String;
    /// `issue-facts`: what only the compositor knows, for a report written elsewhere.
    fn issue_facts(&mut self) -> String;
    /// `issue-report`: write the report zip into HOME; the reply is its path.
    fn issue_report(&mut self) -> Result<String, String>;
    /// Runtime mode only; nothing is written to disk.
    fn set_mode(&mut self, name: &str, mode: HdrMode) -> Result<(), String>;
    fn clear_override(&mut self, name: &str);
    fn config_path(&self) -> Option<PathBuf>;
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

fn report(target: &mut impl Target, names: &[String]) -> String {
    target
        .outputs()
        .iter()
        // perf-ok: small bounded `names`; linear scan beats building an index
        .filter(|status| names.contains(&status.name))
        .map(line)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn handle(target: &mut impl Target, command: &HdrCommand) -> Result<String, Refusal> {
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

    switch(target, command, &chosen, &names).map_err(Refusal)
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
        // perf-ok: small bounded `wants`; linear scan beats building an index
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

    Ok(report(target, names))
}

fn persist(
    target: &mut impl Target,
    names: &[String],
    write: impl Fn(&str, &str) -> String,
) -> Result<(), String> {
    let path = target.config_path().ok_or("no config file to persist to")?;
    let mut text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };

    for name in names {
        text = write(&text, name);
    }

    let temporary = path.with_extension("stilra-tmp");
    let written = (|| -> std::io::Result<()> {
        use std::io::Write as _;
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)
    })();

    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("{}: {error}", path.display()));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubTarget(PathBuf);

    impl Target for StubTarget {
        fn outputs(&mut self) -> Vec<OutputStatus> {
            Vec::new()
        }
        fn report(&mut self) -> String {
            String::new()
        }
        fn issue_facts(&mut self) -> String {
            String::new()
        }
        fn issue_report(&mut self) -> Result<String, String> {
            Ok(String::new())
        }
        fn set_mode(&mut self, _: &str, _: HdrMode) -> Result<(), String> {
            Ok(())
        }
        fn clear_override(&mut self, _: &str) {}
        fn config_path(&self) -> Option<PathBuf> {
            Some(self.0.clone())
        }
    }

    #[test]
    fn persist_refuses_invalid_utf8_instead_of_wiping_config() {
        let dir = std::env::temp_dir().join(format!("stilra-hdr-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.kdl");
        let raw = b"\xff\xfeinvalid-utf8";
        std::fs::write(&path, raw).unwrap();

        let mut target = StubTarget(path.clone());
        let err = persist(&mut target, &["DP-1".into()], |text, _| {
            format!("{text}\nhdr on\n")
        })
        .unwrap_err();
        assert!(err.contains("config.kdl"));
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
