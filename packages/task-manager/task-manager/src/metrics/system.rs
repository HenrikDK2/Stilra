use std::{
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::Path,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Cpu {
    pub total: u64,
    pub idle: u64,
}

impl Cpu {
    pub fn since(self, before: Self) -> Option<Self> {
        Some(Self {
            total: self.total.checked_sub(before.total)?,
            idle: self.idle.checked_sub(before.idle)?,
        })
    }
}

// As in stilra_os::usage, count iowait as idle and don't double-count
// guest time. We need raw ticks to scale individual processes as well.
pub(super) fn cpu() -> Option<Cpu> {
    let mut buffer = [0; 512];
    let length = File::open("/proc/stat").ok()?.read(&mut buffer).ok()?;
    parse_cpu(std::str::from_utf8(&buffer[..length]).ok()?)
}

fn parse_cpu(text: &str) -> Option<Cpu> {
    let mut fields = text.lines().next()?.split_ascii_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let mut total = 0_u64;
    let mut idle = 0_u64;
    for index in 0..8 {
        let ticks = fields.next()?.parse().ok()?;
        total = total.checked_add(ticks)?;
        if index == 3 || index == 4 {
            idle = idle.checked_add(ticks)?;
        }
    }
    Some(Cpu { total, idle })
}

pub(super) fn kilobytes(value: &str) -> Option<u64> {
    let count = value
        .trim()
        .strip_suffix(" kB")?
        .trim()
        .parse::<u64>()
        .ok()?;
    count.checked_mul(1024)
}

pub(super) fn memory() -> Option<(u64, u64)> {
    parse_memory(&fs::read_to_string("/proc/meminfo").ok()?)
}

fn parse_memory(text: &str) -> Option<(u64, u64)> {
    let bytes = |key| {
        text.lines()
            .find_map(|line| kilobytes(line.strip_prefix(key)?))
    };
    let total = bytes("MemTotal:")?;
    let used = total.checked_sub(bytes("MemAvailable:")?)?;
    (total > 0).then_some((total, used))
}

pub(super) fn uptime() -> Option<u64> {
    let text = fs::read_to_string("/proc/uptime").ok()?;
    let value = text.split_ascii_whitespace().next()?;
    value.split('.').next()?.parse().ok()
}

pub(super) type Devices = HashMap<String, u64>;

pub(super) fn disk() -> Option<Devices> {
    let text = fs::read_to_string("/proc/diskstats").ok()?;
    // Only whole hardware-backed devices. Partitions, loopback and stacked
    // logical devices would count the same underlying I/O more than once.
    parse_disks(&text, |name| {
        Path::new("/sys/block").join(name).join("device").exists()
    })
}

fn parse_disks(text: &str, physical: impl Fn(&str) -> bool) -> Option<Devices> {
    let mut devices = Devices::new();
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        let name = fields.nth(2)?;
        if name.starts_with("loop") || name.contains('/') || !physical(name) {
            continue;
        }
        let read: u64 = fields.nth(2)?.parse().ok()?;
        let written = fields.nth(3)?.parse().ok()?;
        // diskstats sectors are always 512 bytes, even on 4K media.
        devices.insert(
            name.to_owned(),
            read.checked_add(written)?.checked_mul(512)?,
        );
    }
    Some(devices)
}

pub(super) fn network() -> Option<Devices> {
    parse_network(&fs::read_to_string("/proc/net/dev").ok()?)
}

fn parse_network(text: &str) -> Option<Devices> {
    let mut devices = Devices::new();
    for line in text.lines().skip(2) {
        let (name, values) = line.rsplit_once(':')?;
        let name = name.trim();
        if name == "lo" {
            continue;
        }
        let mut fields = values.split_ascii_whitespace();
        let received: u64 = fields.next()?.parse().ok()?;
        let sent = fields.nth(7)?.parse().ok()?;
        devices.insert(name.to_owned(), received.checked_add(sent)?);
    }
    Some(devices)
}

pub(super) fn rate(now: &Option<Devices>, before: &Option<Devices>, seconds: f64) -> Option<f64> {
    let previous = before.as_ref()?;
    if seconds <= 0.0 {
        return None;
    }
    // Joining by device avoids spikes when an interface or disk appears.
    now.as_ref()?
        .iter()
        .filter_map(|(name, bytes)| bytes.checked_sub(*previous.get(name)?))
        .reduce(u64::saturating_add)
        .map(|bytes| bytes as f64 / seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_ticks_are_not_charged_twice_and_iowait_counts_as_idle() {
        let first = parse_cpu("cpu 10 0 2 300 4 5 1 0 1 0").unwrap();
        let next = parse_cpu("cpu 20 1 4 320 8 6 3 0 9 2\ncpu0 0").unwrap();
        assert_eq!(
            next.since(first),
            Some(Cpu {
                total: 40,
                idle: 24
            })
        );
        assert_eq!(first.since(next), None);
        assert!(parse_cpu("cpu 2 3").is_none());
    }

    #[test]
    fn ram_is_total_less_available_in_bytes() {
        let text = "MemTotal:   1024 kB\nMemFree:   30 kB\nMemAvailable: 600 kB";
        assert_eq!(parse_memory(text), Some((1_048_576, 434_176)));
        assert_eq!(parse_memory("MemTotal:   1024 kB"), None);
        assert_eq!(parse_memory("MemTotal: 1 kB\nMemAvailable: 2 kB"), None);
    }

    #[test]
    fn disk_traffic_counts_512_byte_sectors_once_per_whole_device() {
        let text = "8 0 sda 5 0 11 1 4 2 9 2 0 0 0
8 1 sda1 5 0 11 1 4 2 9 2 0 0 0";
        let devices = parse_disks(text, |name| name == "sda").unwrap();
        assert_eq!(devices, Devices::from([("sda".into(), 10240)]));
    }

    #[test]
    fn network_traffic_includes_rx_and_tx_but_excludes_loopback() {
        let text = "headers\ncolumns\n lo: 30 1 2 3 4 5 6 7 30 9\n eth0: 42 1 2 3 4 5 6 7 80 9";
        let devices = parse_network(text).unwrap();
        assert_eq!(devices, Devices::from([("eth0".into(), 122)]));
    }

    #[test]
    fn disappearing_and_new_devices_do_not_spike_rates() {
        let old = Some(Devices::from([("a".into(), 500), ("b".into(), 50)]));
        let new = Some(Devices::from([("c".into(), 99999), ("b".into(), 350)]));
        assert_eq!(rate(&new, &old, 2.0), Some(150.0));
        assert_eq!(rate(&old, &new, 2.0), None);
        assert_eq!(rate(&new, &old, 0.0), None);
    }
}
