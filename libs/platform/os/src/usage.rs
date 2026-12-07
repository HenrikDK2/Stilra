//! Aggregate Linux CPU and physical memory usage.

use std::{fs::File, io::Read, path::Path};

/// One observation of the kernel counters. CPU use needs two observations.
/// ```no_run
/// use std::path::Path;
/// use stilra_os::usage::Sample;
/// let sample = Sample::read(Path::new("/proc"));
/// let first = sample.since(None);
/// assert!(first.cpu.is_none());
/// ```
#[derive(Clone, Copy)]
pub struct Sample {
    cpu: Option<Cpu>,
    ram: Option<u8>,
}

/// Available whole percentages (0–100), independent for each resource.
/// ```
/// use stilra_os::usage::Usage;
/// assert_eq!(Usage::default().ram, None);
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub cpu: Option<u8>,
    pub ram: Option<u8>,
}

impl Sample {
    /// Read the aggregate line of `stat` and the memory totals in `meminfo`.
    pub fn read(proc: &Path) -> Self {
        Self {
            cpu: read_prefix(proc, "stat", |text| cpu(text.lines().next()?)),
            ram: read_prefix(proc, "meminfo", ram),
        }
    }

    /// Compare cumulative CPU counters and report the current memory use.
    pub fn since(self, before: Option<Self>) -> Usage {
        Usage {
            cpu: (|| {
                let previous = before?.cpu?;
                let current = self.cpu?;
                let total = current.total.checked_sub(previous.total)?;
                let idle = current.idle.checked_sub(previous.idle)?;
                percent(total.checked_sub(idle)?, total)
            })(),
            ram: self.ram,
        }
    }

    /// Whether both samples observed identical CPU counters.
    pub fn same_cpu(self, before: Self) -> bool {
        self.cpu.is_some() && self.cpu == before.cpu
    }
}

fn read_prefix<T>(proc: &Path, file: &str, parse: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    let mut buffer = [0; 1024];
    let count = File::open(proc.join(file)).ok()?.read(&mut buffer).ok()?;

    parse(std::str::from_utf8(&buffer[..count]).ok()?)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Cpu {
    total: u64,
    idle: u64,
}

fn cpu(line: &str) -> Option<Cpu> {
    let mut fields = line.split_ascii_whitespace();

    if fields.next()? != "cpu" {
        return None;
    }

    // Guest time is already counted in user and nice. I/O wait is idle time.
    let [user, nice, system, idle, wait, irq, softirq, steal] =
        std::array::from_fn(|_| fields.next().and_then(|value| value.parse::<u64>().ok()));
    let idle = idle?.checked_add(wait?)?;
    let total = [user?, nice?, system?, idle, irq?, softirq?, steal?]
        .into_iter()
        .try_fold(0_u64, u64::checked_add)?;

    Some(Cpu { total, idle })
}

fn ram(text: &str) -> Option<u8> {
    let kilobytes = |key| {
        text.lines().find_map(|line| {
            let mut fields = line.strip_prefix(key)?.split_ascii_whitespace();
            let value = fields.next()?.parse::<u64>().ok()?;
            (fields.next()? == "kB").then_some(value)
        })
    };

    let total = kilobytes("MemTotal:")?;
    let available = kilobytes("MemAvailable:")?;

    percent(total.saturating_sub(available), total)
}

fn percent(used: u64, total: u64) -> Option<u8> {
    (total > 0).then(|| {
        let numerator = u128::from(used) * 100 + u128::from(total / 2);
        (numerator / u128::from(total)) as u8
    })
}
