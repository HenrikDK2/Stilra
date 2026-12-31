use std::{
    fs::{self, File},
    io::BufRead,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cpu {
    pub total: u64,
    pub idle: u64,
    pub user: u64,
    pub system: u64,
    pub iowait: Option<u64>,
    pub steal: u64,
}

impl Cpu {
    pub fn usage(self) -> Option<f64> {
        super::percent(self.total.checked_sub(self.idle)?, self.total)
    }

    pub fn since(self, before: Self) -> Option<Self> {
        Some(Self {
            total: self.total.checked_sub(before.total)?,
            idle: self.idle.checked_sub(before.idle)?,
            user: self.user.checked_sub(before.user)?,
            system: self.system.checked_sub(before.system)?,
            // Linux can revise iowait down while combined idle and total
            // still advance. Only the wait breakdown is missing then.
            iowait: self.iowait?.checked_sub(before.iowait?),
            steal: self.steal.checked_sub(before.steal)?,
        })
    }
}

#[derive(Default)]
pub struct Cpus {
    pub aggregate: Option<Cpu>,
    cores: Vec<(u32, Cpu)>,
    pub interrupts: Option<u64>,
    pub context_switches: Option<u64>,
}

impl Cpus {
    pub fn clear(&mut self) {
        self.aggregate = None;
        self.cores.clear();
        self.interrupts = None;
        self.context_switches = None;
    }

    #[inline]
    pub fn core_count(&self) -> usize {
        self.cores.len()
    }

    pub fn usage(&self, before: &Self) -> Vec<(u32, Option<f64>)> {
        // Linux logical CPU ids may have gaps and may change between samples.
        let mut prev_idx = 0;
        self.cores
            .iter()
            .map(|&(id, ticks)| {
                while prev_idx < before.cores.len() && before.cores[prev_idx].0 < id {
                    prev_idx += 1;
                }
                let percent = before
                    .cores
                    .get(prev_idx)
                    .filter(|&&(prev_id, _)| prev_id == id)
                    .and_then(|&(_, old)| ticks.since(old)?.usage());
                (id, percent)
            })
            .collect()
    }
}

pub(super) fn cpu_into(buf: &mut Vec<u8>, out: &mut Cpus) {
    use std::io::Read;
    out.clear();
    buf.clear();
    let Ok(mut file) = File::open("/proc/stat") else {
        return;
    };
    if file.read_to_end(buf).is_err() {
        return;
    }
    if parse_cpus_into(buf, out).is_none() {
        out.clear();
    }
}

#[inline]
pub fn parse_cpus_into(bytes: &[u8], out: &mut Cpus) -> Option<()> {
    out.clear();
    let mut sorted = true;
    let mut last_id = None;
    for raw in bytes.split(|&b| b == b'\n') {
        if raw.is_empty() {
            continue;
        }
        let Ok(line) = std::str::from_utf8(raw) else {
            continue;
        };
        let mut fields = line.split_ascii_whitespace();
        let tag = fields.next()?;
        match tag {
            "cpu" => out.aggregate = parse_cpu(fields),
            "intr" => out.interrupts = fields.next().and_then(|value| value.parse().ok()),
            "ctxt" => {
                out.context_switches = fields.next().and_then(|value| value.parse().ok());
                break;
            }
            name => {
                if let Some(id) = name
                    .strip_prefix("cpu")
                    .and_then(|id| id.parse::<u32>().ok())
                    && let Some(ticks) = parse_cpu(fields)
                {
                    if let Some(prev) = last_id
                        && id <= prev
                    {
                        sorted = false;
                    }

                    last_id = Some(id);
                    out.cores.push((id, ticks));
                }
            }
        }
    }

    if !sorted {
        out.cores.sort_unstable_by_key(|&(id, _)| id);
        out.cores.dedup_by_key(|entry| entry.0);
    }
    Some(())
}

pub fn parse_cpus(mut reader: impl BufRead) -> Option<Cpus> {
    let mut buf = Vec::with_capacity(4096);
    reader.read_to_end(&mut buf).ok()?;
    let mut cpus = Cpus::default();
    parse_cpus_into(&buf, &mut cpus)?;
    Some(cpus)
}

// As in stilra_os::usage, count iowait as idle and don't double-count
// guest time. We need raw ticks to scale individual processes as well.
fn parse_cpu<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<Cpu> {
    let mut next = || fields.next()?.parse::<u64>().ok();
    let user = next()?.checked_add(next()?)?;
    let kernel = next()?;
    let idle = next()?;
    let iowait = next()?;
    let idle = idle.checked_add(iowait)?;
    let system = kernel.checked_add(next()?)?.checked_add(next()?)?;
    let steal = next()?;
    let total = user
        .checked_add(system)?
        .checked_add(idle)?
        .checked_add(steal)?;
    Some(Cpu {
        total,
        idle,
        user,
        system,
        iowait: Some(iowait),
        steal,
    })
}

pub(super) fn load() -> [Option<f64>; 3] {
    let values = fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let mut fields = values.split_ascii_whitespace();
    std::array::from_fn(|_| fields.next()?.parse().ok())
}

pub(super) fn memory_pressure() -> Option<f64> {
    parse_pressure(&fs::read_to_string("/proc/pressure/memory").ok()?)
}

// PSI "some" measures time at least one task stalled on memory pressure.
fn parse_pressure(text: &str) -> Option<f64> {
    let some = text.lines().find_map(|line| line.strip_prefix("some "))?;
    let percent = some
        .split_ascii_whitespace()
        .find_map(|field| field.strip_prefix("avg10=")?.parse::<f64>().ok())?;
    (0.0..=100.0).contains(&percent).then_some(percent)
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

#[derive(Default)]
pub struct Memory {
    pub ram: Option<(u64, u64)>,
    pub swap: Option<(u64, u64)>,
    pub cached: Option<u64>,
}

pub(super) fn memory() -> Memory {
    fs::read_to_string("/proc/meminfo")
        .map(|text| parse_memory(&text))
        .unwrap_or_default()
}

#[inline]
pub fn parse_memory(text: &str) -> Memory {
    let mut mem_total = None;
    let mut mem_avail = None;
    let mut swap_total = None;
    let mut swap_free = None;
    let mut cached = None;
    for line in text.lines() {
        if mem_total.is_none()
            && let Some(rest) = line.strip_prefix("MemTotal:")
        {
            mem_total = kilobytes(rest);
        } else if mem_avail.is_none()
            && let Some(rest) = line.strip_prefix("MemAvailable:")
        {
            mem_avail = kilobytes(rest);
        } else if cached.is_none()
            && let Some(rest) = line.strip_prefix("Cached:")
        {
            cached = kilobytes(rest);
        } else if swap_total.is_none()
            && let Some(rest) = line.strip_prefix("SwapTotal:")
        {
            swap_total = kilobytes(rest);
        } else if swap_free.is_none()
            && let Some(rest) = line.strip_prefix("SwapFree:")
        {
            swap_free = kilobytes(rest);
        }

        if mem_total.is_some()
            && mem_avail.is_some()
            && cached.is_some()
            && swap_total.is_some()
            && swap_free.is_some()
        {
            break;
        }
    }

    let ram = mem_total
        .filter(|&total| total > 0)
        .and_then(|total| Some((total, total.checked_sub(mem_avail?)?)));
    let swap = swap_total.and_then(|total| Some((total, total.checked_sub(swap_free?)?)));
    Memory { ram, swap, cached }
}

pub(super) fn uptime() -> Option<u64> {
    let text = fs::read_to_string("/proc/uptime").ok()?;
    let value = text.split_ascii_whitespace().next()?;
    value.split('.').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn guest_ticks_are_not_charged_twice_and_iowait_counts_as_idle() {
        let first = parse_cpu("10 0 2 300 4 5 1 0 1 0".split_whitespace()).unwrap();
        let next = parse_cpu("20 1 4 320 8 6 3 0 9 2".split_whitespace()).unwrap();
        assert_eq!(
            next.since(first),
            Some(Cpu {
                total: 40,
                idle: 24,
                user: 11,
                system: 5,
                iowait: Some(4),
                steal: 0
            })
        );
        assert_eq!(first.since(next), None);
        assert!(parse_cpu("2 3".split_whitespace()).is_none());
    }

    #[test]
    fn ram_is_total_less_available_in_bytes() {
        let text = "MemTotal:   1024 kB\nMemFree:   30 kB\nMemAvailable: 600 kB";
        assert_eq!(parse_memory(text).ram, Some((1_048_576, 434_176)));
        assert_eq!(parse_memory("MemTotal:   1024 kB").ram, None);
        assert_eq!(parse_memory("MemTotal: 1 kB\nMemAvailable: 2 kB").ram, None);
    }

    #[test]
    fn memory_pressure_uses_only_the_short_some_window() {
        let text = "some avg10=2.75 avg60=4.5 total=400\nfull avg10=0.12";
        assert_eq!(parse_pressure(text), Some(2.75));
        assert_eq!(parse_pressure("full avg10=1.2"), None);
        assert_eq!(parse_pressure("some avg10=nan"), None);
    }

    #[test]
    fn interrupt_count_excludes_per_irq_columns() {
        let cpu = parse_cpus(&b"cpu 1 2 3 4 5 6 7 8\nintr 100 1 5 9\nctxt 123\n"[..]).unwrap();
        assert_eq!(cpu.interrupts, Some(100));
        assert_eq!(cpu.context_switches, Some(123));
    }
}
