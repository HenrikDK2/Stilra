//! System facts read from `/proc`, `/sys` and `/etc` only: no program is run, nothing
//! personal (no user names, hostnames, network addresses, window titles or clipboard).
use std::{fmt::Write, fs, path::Path};

fn first_line(path: impl AsRef<Path>) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.lines().next()?.trim().to_owned())
}

fn field(text: &str, key: &str) -> Option<String> {
    text.lines()
        .find_map(|row| {
            row.strip_prefix(key)?
                .trim_start_matches([' ', '\t'])
                .strip_prefix(':')
        })
        .map(|value| value.trim().to_owned())
}

fn os_release() -> String {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let pick = |key: &str| {
        text.lines()
            .find_map(|row| row.strip_prefix(key)?.strip_prefix('='))
            .map(|value| value.trim_matches('"').to_owned())
    };

    pick("PRETTY_NAME")
        .or_else(|| pick("NAME"))
        .unwrap_or_else(|| "unknown".into())
}

/// One line per graphics device: PCI ids and the bound kernel driver.
fn gpus() -> Vec<String> {
    let Ok(read) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };

    let mut cards: Vec<_> = read
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let digits = name.strip_prefix("card")?;
            digits
                .chars()
                .all(|c| c.is_ascii_digit())
                .then(|| (name, entry.path()))
        })
        .collect();
    cards.sort_unstable();

    cards
        .into_iter()
        .map(|(name, path)| {
            let device = path.join("device");
            let id = |file: &str| first_line(device.join(file)).unwrap_or_else(|| "?".into());
            let driver = fs::read_link(device.join("driver"))
                .ok()
                .and_then(|link| link.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "?".into());
            format!(
                "{name}: vendor {} device {} driver {driver}",
                id("vendor"),
                id("device")
            )
        })
        .collect()
}

pub fn system() -> String {
    let mut out = String::new();
    let cpu = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let memory = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let _ = writeln!(out, "os: {}", os_release());
    let _ = writeln!(
        out,
        "kernel: {}",
        first_line("/proc/sys/kernel/osrelease").unwrap_or_else(|| "unknown".into())
    );
    let _ = writeln!(
        out,
        "cpu: {}",
        field(&cpu, "model name").unwrap_or_else(|| "unknown".into())
    );
    let _ = writeln!(
        out,
        "memory: {}",
        field(&memory, "MemTotal").unwrap_or_else(|| "unknown".into())
    );

    for gpu in gpus() {
        let _ = writeln!(out, "gpu {gpu}");
    }

    out
}

#[cfg(test)]
mod tests {
    use super::field;

    #[test]
    fn field_parses_proc_cpuinfo_tabs_and_mixed_horizontal_whitespace() {
        let cpuinfo = "\
processor\t: 0
vendor_id\t: AuthenticAMD
model name\t: AMD Ryzen 9 7950X 16-Core Processor
cpu MHz\t\t: 4500.000
";
        assert_eq!(
            field(cpuinfo, "model name").as_deref(),
            Some("AMD Ryzen 9 7950X 16-Core Processor")
        );
        assert_eq!(
            field("model name \t : Custom CPU  ", "model name").as_deref(),
            Some("Custom CPU")
        );
    }

    #[test]
    fn field_parses_proc_meminfo_spaces() {
        let meminfo = "\
MemTotal:       32841216 kB
MemFree:         8123456 kB
";
        assert_eq!(field(meminfo, "MemTotal").as_deref(), Some("32841216 kB"));
    }

    #[test]
    fn field_rejects_prefix_collisions_and_missing_keys() {
        let text = "\
model name extra: should not match
MemTotalExtra: 123 kB
model name\t\t
";
        assert_eq!(field(text, "model name"), None);
        assert_eq!(field(text, "MemTotal"), None);
        assert_eq!(field("", "model name"), None);
    }
}
