//! Machine summary block of the desktop report.

use crate::common::Result;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

const CPU_GOVERNOR: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor";
const CPU_DIRECTORY: &str = "/sys/devices/system/cpu";

/// One `key: value` field of a /proc style text.
pub fn cpuinfo_field(text: &str, key: &str) -> Result<String> {
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim().to_owned())
        .ok_or_else(|| format!("report: no {key:?} field"))
}

fn proc_field(path: &str, key: &str) -> Result<String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;

    cpuinfo_field(&text, key)
}

fn physical_core_count() -> usize {
    let mut cores = BTreeSet::new();
    let read = |path: &Path| {
        fs::read_to_string(path)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };

    for entry in fs::read_dir(CPU_DIRECTORY).into_iter().flatten().flatten() {
        let topology = entry.path().join("topology");
        let name = entry.file_name().to_string_lossy().into_owned();

        if name.starts_with("cpu") && topology.join("core_id").exists() {
            let package = read(&topology.join("physical_package_id"));
            cores.insert((read(&topology.join("core_id")), package));
        }
    }

    cores.len()
}

/// Facts of the machine line block.
pub struct Machine {
    pub model: String,
    pub physical: usize,
    pub logical: usize,
    pub memory: String,
    pub kernel: String,
    pub governor: String,
}

pub fn describe(machine: &Machine, size: &str, revision: &str, rustc: &str) -> String {
    format!(
        "{} · {} physical cores · {} available logical CPUs · {} RAM  \n\
         Linux {} · governor {} · headless software renderer, {size} · 120 Hz callback pacing  \n\
         {revision} · {rustc}",
        machine.model,
        machine.physical,
        machine.logical,
        machine.memory,
        machine.kernel,
        machine.governor,
    )
}

fn logical_cpus() -> usize {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let list = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .unwrap_or("");

    crate::slot::parse_cpu_list(list.trim()).len()
}

/// CPU, memory, kernel, governor, renderer and source revision.
pub fn machine_summary(size: &str, revision: &str) -> Result<String> {
    let governor = fs::read_to_string(CPU_GOVERNOR)
        .map_or_else(|_| "unavailable".to_owned(), |text| text.trim().to_owned());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let rustc = Command::new("rustc")
        .arg("--version")
        .output()
        .map_err(|e| format!("rustc: {e}"))?;
    let machine = Machine {
        model: proc_field("/proc/cpuinfo", "model name")?,
        physical: physical_core_count(),
        logical: logical_cpus(),
        memory: proc_field("/proc/meminfo", "MemTotal")?,
        kernel: kernel.trim().to_owned(),
        governor,
    };

    Ok(describe(
        &machine,
        size,
        revision,
        String::from_utf8_lossy(&rustc.stdout).trim(),
    ))
}
