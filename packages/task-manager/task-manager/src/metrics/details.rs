//! Current hardware and device readings. Retain one baseline per live device.
use std::{collections::BTreeMap, fs, ops::Add, path::Path};

mod hardware;
pub use hardware::Hardware;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub hardware: Hardware,
    pub disk: Disk,
    pub network: Interface,
    pub disks: Vec<Disk>,
    pub interfaces: Vec<Interface>,
}

#[derive(Clone, Debug, Default)]
pub struct Disk {
    pub name: String,
    /// Bytes per second.
    pub read: Option<f64>,
    pub write: Option<f64>,
    /// Percent busy. The aggregate shows the busiest physical disk.
    pub activity: Option<f64>,
    pub latency_ms: Option<f64>,
    pub iops: Option<f64>,
    /// In-flight requests at sample time.
    pub queue: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct Interface {
    pub name: String,
    /// Bytes per second.
    pub receive: Option<f64>,
    pub send: Option<f64>,
    /// Combined packets per second.
    pub packets: Option<f64>,
    /// Cumulative counters for the current interface lifetime.
    pub errors: Option<u64>,
    pub dropped: Option<u64>,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
}

#[derive(Default)]
pub struct Sampler {
    hardware: hardware::Cache,
    disks: BTreeMap<String, DiskStats>,
    interfaces: BTreeMap<String, NetStats>,
}

impl Sampler {
    pub fn sample(&mut self, elapsed: f64) -> Details {
        // Clear inaccessible baselines too. Otherwise the next successful
        // poll would attribute several intervals of traffic to just one.
        let disks = parse_disks(
            &fs::read_to_string("/proc/diskstats").unwrap_or_default(),
            |name| Path::new("/sys/block").join(name).join("device").exists(),
        );
        let interfaces = parse_network(&fs::read_to_string("/proc/net/dev").unwrap_or_default());
        let (disk, rows) = disk_rates(&disks, &self.disks, elapsed);
        let (network, links) = network_rates(&interfaces, &self.interfaces, elapsed);
        self.disks = disks;
        self.interfaces = interfaces;
        Details {
            hardware: self.hardware.sample(),
            disk,
            disks: rows,
            network,
            interfaces: links,
        }
    }
}

struct DiskStats {
    read: u64,
    write: u64,
    reads: u64,
    writes: u64,
    read_ms: u64,
    write_ms: u64,
    queue: u64,
    busy_ms: u64,
}

fn parse_disks(text: &str, physical: impl Fn(&str) -> bool) -> BTreeMap<String, DiskStats> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let name = fields.nth(2)?;
            // Ignore partitions, stacked volumes and loop devices to avoid
            // counting their traffic a second time on the backing disk.
            if name.starts_with("loop") || name.contains('/') || !physical(name) {
                return None;
            }
            let mut value = || fields.next()?.parse::<u64>().ok();
            let reads = value()?;
            value()?;
            // diskstats always uses 512-byte sectors, including on 4K media.
            let read = value()?.checked_mul(512)?;
            let read_ms = value()?;
            let writes = value()?;
            value()?;
            let write = value()?.checked_mul(512)?;
            let write_ms = value()?;
            let queue = value()?;
            let busy_ms = value()?;
            Some((
                name.to_owned(),
                DiskStats {
                    read,
                    write,
                    reads,
                    writes,
                    read_ms,
                    write_ms,
                    queue,
                    busy_ms,
                },
            ))
        })
        .collect()
}

fn rate(current: u64, previous: u64, seconds: f64) -> Option<f64> {
    let delta = current.checked_sub(previous)?;
    (seconds > 0.0).then(|| delta as f64 / seconds)
}

fn disk_rates(
    now: &BTreeMap<String, DiskStats>,
    before: &BTreeMap<String, DiskStats>,
    seconds: f64,
) -> (Disk, Vec<Disk>) {
    let mut total = Disk::default();
    let mut operations = 0.0;
    let mut duration = 0.0;
    let mut rows = Vec::with_capacity(now.len());
    for (name, stats) in now {
        let mut row = Disk {
            name: name.clone(),
            queue: Some(stats.queue),
            ..Disk::default()
        };
        if let Some(old) = before.get(name).filter(|_| seconds > 0.0) {
            row.read = rate(stats.read, old.read, seconds);
            row.write = rate(stats.write, old.write, seconds);
            row.activity =
                rate(stats.busy_ms, old.busy_ms, seconds).map(|ms| (ms / 10.0).min(100.0));
            let counts = stats
                .reads
                .checked_sub(old.reads)
                .zip(stats.writes.checked_sub(old.writes));
            let times = stats
                .read_ms
                .checked_sub(old.read_ms)
                .zip(stats.write_ms.checked_sub(old.write_ms));
            if let Some((reads, writes)) = counts {
                let count = reads as f64 + writes as f64;
                row.iops = Some(count / seconds);
                if let Some((read_ms, write_ms)) = times.filter(|_| count > 0.0) {
                    let elapsed = read_ms as f64 + write_ms as f64;
                    row.latency_ms = Some(elapsed / count);
                    operations += count;
                    duration += elapsed;
                }
            }
        }
        rows.push(row);
    }
    total.read = rows.iter().filter_map(|row| row.read).reduce(f64::add);
    total.write = rows.iter().filter_map(|row| row.write).reduce(f64::add);
    total.activity = rows.iter().filter_map(|row| row.activity).reduce(f64::max);
    total.iops = rows.iter().filter_map(|row| row.iops).reduce(f64::add);
    total.latency_ms = (operations > 0.0).then(|| duration / operations);
    total.queue = rows
        .iter()
        .filter_map(|row| row.queue)
        .reduce(u64::saturating_add);
    (total, rows)
}

struct NetStats {
    received: u64,
    sent: u64,
    rx_packets: u64,
    tx_packets: u64,
    errors: Option<u64>,
    dropped: Option<u64>,
}

fn parse_network(text: &str) -> BTreeMap<String, NetStats> {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, fields) = line.rsplit_once(':')?;
            let name = name.trim();
            if name.is_empty() || name == "lo" {
                return None;
            }
            let mut values = fields
                .split_ascii_whitespace()
                .map(|field| field.parse::<u64>().ok());
            let received = values.next()??;
            let rx_packets = values.next()??;
            let rx_errors = values.next()??;
            let rx_dropped = values.next()??;
            let sent = values.nth(4)??;
            let tx_packets = values.next()??;
            let errors = rx_errors.checked_add(values.next()??);
            let dropped = rx_dropped.checked_add(values.next()??);
            Some((
                name.to_owned(),
                NetStats {
                    received,
                    sent,
                    rx_packets,
                    tx_packets,
                    errors,
                    dropped,
                },
            ))
        })
        .collect()
}

fn network_rates(
    now: &BTreeMap<String, NetStats>,
    before: &BTreeMap<String, NetStats>,
    seconds: f64,
) -> (Interface, Vec<Interface>) {
    let mut rows = Vec::with_capacity(now.len());
    for (name, stats) in now {
        let mut row = Interface {
            name: name.clone(),
            errors: stats.errors,
            dropped: stats.dropped,
            rx_bytes: Some(stats.received),
            tx_bytes: Some(stats.sent),
            ..Interface::default()
        };
        if let Some(old) = before.get(name) {
            row.receive = rate(stats.received, old.received, seconds);
            row.send = rate(stats.sent, old.sent, seconds);
            row.packets = rate(stats.rx_packets, old.rx_packets, seconds)
                .zip(rate(stats.tx_packets, old.tx_packets, seconds))
                .map(|(received, sent)| received + sent);
        }
        rows.push(row);
    }
    let total = Interface {
        receive: rows.iter().filter_map(|row| row.receive).reduce(f64::add),
        send: rows.iter().filter_map(|row| row.send).reduce(f64::add),
        packets: rows.iter().filter_map(|row| row.packets).reduce(f64::add),
        errors: rows
            .iter()
            .filter_map(|row| row.errors)
            .reduce(u64::saturating_add),
        dropped: rows
            .iter()
            .filter_map(|row| row.dropped)
            .reduce(u64::saturating_add),
        rx_bytes: rows
            .iter()
            .filter_map(|row| row.rx_bytes)
            .reduce(u64::saturating_add),
        tx_bytes: rows
            .iter()
            .filter_map(|row| row.tx_bytes)
            .reduce(u64::saturating_add),
        ..Interface::default()
    };
    (total, rows)
}
