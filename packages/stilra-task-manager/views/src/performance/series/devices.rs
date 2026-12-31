use super::{Dashboard, DetailPoint, Unit, Window, count, format::grouped, number, plural, size};
use crate::metrics::gpu::GpuSample;

impl Window<'_> {
    // The sampler emits each snapshot in BTreeMap order. Advance through
    // each history slice once, sharing each match across the four traces.
    fn devices<R>(
        &self,
        current: &[R],
        rows: fn(&DetailPoint) -> &[R],
        name: fn(&R) -> &str,
        labels: [(&str, Unit); 4],
        values: fn(&R) -> [Option<f64>; 4],
    ) -> Vec<super::Series> {
        let mut extra = Vec::with_capacity(current.len() * 4);
        let mut cursors: Vec<_> = self.0.iter().map(|p| rows(p).iter().peekable()).collect();
        for device in current {
            let key = name(device);
            let mut channels = labels.map(|_| Vec::with_capacity(self.0.len()));
            for cursor in &mut cursors {
                while cursor.next_if(|row| name(row) < key).is_some() {}
                let sample = cursor
                    .next_if(|row| name(row) == key)
                    .map_or([None; 4], values);
                for (channel, n) in channels.iter_mut().zip(sample) {
                    channel.push(n.filter(|v| v.is_finite()));
                }
            }
            for ((label, unit), samples) in labels.into_iter().zip(channels) {
                extra.push(self.series(format!("{key} · {label}"), unit, samples));
            }
        }
        extra
    }

    pub(super) fn disk(&self, point: &DetailPoint) -> Dashboard {
        let disk = &point.devices.disk;
        let disks = &point.devices.disks;
        let extra = self.devices(
            disks,
            |p| &p.devices.disks,
            |row| &row.name,
            [
                ("Read", Unit::Rate),
                ("Write", Unit::Rate),
                ("Activity", Unit::Percent),
                ("Latency", Unit::Milliseconds),
            ],
            |row| [row.read, row.write, row.activity, row.latency_ms],
        );
        Dashboard {
            subtitle: format!("All disks   ·   {}", plural(disks.len(), "device")),
            main: self.trace("Disk transfers", Unit::Rate, |p| p.summary.disk),
            facts: [
                ("Latency", number(disk.latency_ms, |n| format!("{n:.2} ms"))),
                ("In flight", number(disk.queue, grouped)),
                ("Operations/s", count(disk.iops)),
                (
                    "Busiest disk",
                    number(disk.activity, |n| format!("{n:.0}%")),
                ),
            ],
            graphs: vec![
                self.trace("Read", Unit::Rate, |p| p.disk_read),
                self.trace("Write", Unit::Rate, |p| p.disk_write),
                self.trace("Activity", Unit::Percent, |p| p.devices.disk.activity),
            ],
            extra,
            sensors: Vec::new(),
        }
    }

    pub(super) fn network(&self, point: &DetailPoint) -> Dashboard {
        let network = &point.devices.network;
        let interfaces = &point.devices.interfaces;
        let extra = self.devices(
            interfaces,
            |p| &p.devices.interfaces,
            |row| &row.name,
            [
                ("Receive", Unit::Rate),
                ("Send", Unit::Rate),
                ("Packets/s", Unit::Count),
                ("Dropped", Unit::Count),
            ],
            |row| {
                [
                    row.receive,
                    row.send,
                    row.packets,
                    row.dropped.map(|n| n as f64),
                ]
            },
        );
        Dashboard {
            subtitle: format!(
                "All interfaces   ·   {}",
                plural(interfaces.len(), "interface")
            ),
            main: self.trace("Network traffic", Unit::Rate, |p| p.summary.network),
            facts: [
                ("Received", size(network.rx_bytes)),
                ("Sent", size(network.tx_bytes)),
                ("Packets/s", count(network.packets)),
                ("Errors", number(network.errors, grouped)),
            ],
            graphs: vec![
                self.trace("Receive", Unit::Rate, |p| p.network_receive),
                self.trace("Send", Unit::Rate, |p| p.network_send),
                self.trace("Packets/s", Unit::Count, |p| p.devices.network.packets),
            ],
            extra,
            sensors: Vec::new(),
        }
    }

    pub(super) fn gpu(&self, point: &DetailPoint, gpu_id: Option<&str>) -> Dashboard {
        let empty = GpuSample::default();
        let current = match gpu_id {
            Some(id) => point.gpus.iter().find(|row| row.id == id),
            None => point.gpus.first(),
        }
        .unwrap_or(&empty);
        let id = gpu_id.unwrap_or(&current.id);
        let trace = |title: &str, unit: Unit, read: fn(&GpuSample) -> Option<f64>| {
            self.trace(title, unit, |sample| {
                read(sample.gpus.iter().find(|row| row.id == id)?)
            })
        };
        let mut extra = Vec::new();
        for (engine, _) in &current.engines {
            extra.push(self.trace(engine, Unit::Percent, |p| {
                let row = p.gpus.iter().find(|row| row.id == id)?;
                row.engines.iter().find(|(name, _)| name == engine)?.1
            }));
        }
        let sensors = [
            trace("Hotspot", Unit::Temperature, |gpu| gpu.hotspot),
            trace("Memory temperature", Unit::Temperature, |gpu| {
                gpu.memory_temperature
            }),
            trace("Fan speed", Unit::Fan, |gpu| gpu.fan_rpm),
        ]
        .into_iter()
        .filter(|series| series.samples.iter().any(Option::is_some))
        .collect();
        let clock = |n: f64| format!("{} MHz", grouped(n.round() as u64));
        Dashboard {
            subtitle: if !current.name.is_empty() {
                current.name.clone()
            } else if !current.driver.is_empty() {
                current.driver.clone()
            } else {
                "No GPU telemetry".into()
            },
            main: trace("GPU usage", Unit::Percent, |gpu| gpu.utilization),
            facts: [
                ("GPU clock", number(current.mhz, clock)),
                ("Memory clock", number(current.memory_mhz, clock)),
                (
                    "Temperature",
                    number(current.temperature, |n| format!("{n:.0} °C")),
                ),
                ("Power", number(current.watts, |n| format!("{n:.0} W"))),
            ],
            graphs: vec![
                trace("VRAM", Unit::Bytes, |gpu| gpu.vram_used.map(|n| n as f64))
                    .limit(current.vram_total)
                    .ratio(current.vram_total),
                trace("Shared", Unit::Bytes, |gpu| {
                    gpu.shared_used.map(|n| n as f64)
                })
                .limit(current.shared_total)
                .ratio(current.shared_total),
            ],
            extra,
            sensors,
        }
    }
}
