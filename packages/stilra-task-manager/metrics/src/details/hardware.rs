#[derive(Clone, Debug, Default)]
pub struct Hardware {
    pub model: Option<String>,
    pub sockets: Option<usize>,
    pub cores: Option<usize>,
    pub logical: Option<usize>,
    /// Current clock of CPU 0 in MHz.
    pub mhz: Option<f64>,
}

use std::{collections::HashSet, fs};

#[derive(Default)]
pub(super) struct Cache {
    online: Option<String>,
    topology: Option<Hardware>,
}

impl Cache {
    pub fn sample(&mut self) -> Hardware {
        // Large systems can expose megabytes of cpuinfo. Reparse only
        // after a change to the set of online processors.
        let online = fs::read_to_string("/sys/devices/system/cpu/online").ok();
        if self.topology.is_none() || self.online != online {
            self.online = online;
            self.topology = fs::read_to_string("/proc/cpuinfo")
                .ok()
                .map(|text| topology(&text));
        }
        let mut hardware = self.topology.clone().unwrap_or_default();
        hardware.mhz = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
            .ok()
            .and_then(|khz| khz.trim().parse::<u64>().ok())
            .filter(|khz| *khz > 0)
            .map(|khz| khz as f64 / 1000.0);
        hardware
    }
}

fn topology(text: &str) -> Hardware {
    let mut model = None;
    let mut sockets = HashSet::new();
    let mut cores = HashSet::new();
    let mut logical = 0;
    let mut packages_known = true;
    let mut cores_known = true;
    for block in text.split("\n\n") {
        let mut processor = false;
        let mut package = None;
        let mut core = None;
        for (key, value) in block.lines().filter_map(|line| line.split_once(':')) {
            let value = value.trim();
            match key.trim() {
                "processor" => processor = value.parse::<usize>().is_ok(),
                "model name" if model.is_none() && !value.is_empty() => {
                    model = Some(value.to_owned())
                }
                "physical id" => package = value.parse::<u32>().ok(),
                "core id" => core = value.parse::<u32>().ok(),
                _ => {}
            }
        }
        if !processor {
            continue;
        }
        logical += 1;
        if let Some(socket) = package {
            sockets.insert(socket);
        } else {
            packages_known = false;
        }
        if let Some(pair) = package.zip(core) {
            cores.insert(pair);
        } else {
            cores_known = false;
        }
    }
    Hardware {
        model,
        sockets: (packages_known && logical > 0).then_some(sockets.len()),
        cores: (cores_known && logical > 0).then_some(cores.len()),
        logical: (logical > 0).then_some(logical),
        mhz: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topology_distinguishes_siblings_and_reused_core_numbers() {
        let cpu = topology(
            "processor: 0\nmodel name: Example\nphysical id: 0\ncore id: 0\n\nprocessor: 1\nphysical id: 0\ncore id: 0\n\nprocessor: 2\nphysical id: 1\ncore id: 0",
        );
        assert_eq!(cpu.model.as_deref(), Some("Example"));
        assert_eq!(cpu.logical, Some(3));
        assert_eq!(cpu.sockets, Some(2));
        assert_eq!(cpu.cores, Some(2));
        let unknown = topology("processor: 0\n\nprocessor: 1\nphysical id: 0\ncore id: 0");
        assert_eq!(unknown.logical, Some(2));
        assert_eq!(unknown.sockets, None);
        assert_eq!(unknown.cores, None);
    }
}
