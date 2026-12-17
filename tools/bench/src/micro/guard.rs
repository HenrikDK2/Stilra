//! Contention guard: pin the benchmark processes to a fixed CPU set, and measure the host's
//! other load around a benchmark so a run beside busy processes reads "contended".
//!
//! Other load on the pinned CPUs is their busy time in `/proc/stat` minus this process and its
//! children (`/proc/self/stat`), as CPUs' worth over the window. A run is contended when that
//! exceeds the pinned set's spare capacity (the CPUs beyond the one thread a benchmark uses).

use std::collections::BTreeMap;
use std::fs;
use std::time::Instant;

const TICKS_PER_SECOND: f64 = 100.0;
/// CPUs' worth of other work tolerated beyond the spare capacity.
const TOLERANCE: f64 = 0.1;
/// Processes under this share of a CPU are not worth naming.
const NOTABLE: f64 = 0.05;

#[derive(Debug, PartialEq)]
pub enum Pin {
    /// The last allowed CPU: core 0 tends to take the interrupts.
    Auto,
    Off,
    List(Vec<usize>),
}

pub fn parse_pin(text: &str) -> Result<Pin, String> {
    match text {
        "auto" => Ok(Pin::Auto),
        "off" => Ok(Pin::Off),
        list => parse_cpus(list)
            .map(Pin::List)
            .ok_or_else(|| "--pin takes auto, off or CPUs like 2, 2,3 or 2-5".into()),
    }
}

/// CPU numbers of `2,4-6`, ascending; `None` when empty or malformed.
pub fn parse_cpus(text: &str) -> Option<Vec<usize>> {
    let mut cpus = Vec::new();

    for part in text.trim().split(',') {
        let (head, tail) = part.split_once('-').unwrap_or((part, part));
        let (first, last): (usize, usize) = (head.parse().ok()?, tail.parse().ok()?);

        if first > last || last >= 1024 {
            return None;
        }

        cpus.extend(first..=last);
    }

    cpus.sort_unstable();
    cpus.dedup();

    Some(cpus)
}

/// CPUs this process may run on (`Cpus_allowed_list` of `/proc/self/status`).
fn allowed_cpus() -> Vec<usize> {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();

    status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .and_then(parse_cpus)
        .unwrap_or_default()
}

pub struct Guard {
    /// CPUs the benchmarks may use: the pinned set, or every allowed CPU.
    pub cpus: Vec<usize>,
    pinned: bool,
}

impl Guard {
    pub fn new(pin: &Pin) -> Guard {
        let allowed = allowed_cpus();

        match pin {
            Pin::Off => Guard {
                cpus: allowed,
                pinned: false,
            },
            Pin::List(cpus) => Guard {
                cpus: cpus.clone(),
                pinned: true,
            },
            Pin::Auto => match allowed.last() {
                Some(&last) if allowed.len() > 1 => Guard {
                    cpus: vec![last],
                    pinned: true,
                },
                _ => Guard {
                    cpus: allowed,
                    pinned: false,
                },
            },
        }
    }

    /// The `--pin` value for a benchmark process, when pinning.
    pub fn pin_argument(&self) -> Option<String> {
        let cpus: Vec<String> = self.cpus.iter().map(usize::to_string).collect();

        self.pinned.then(|| cpus.join(","))
    }

    pub fn mark(&self) -> Mark {
        let stat = fs::read_to_string("/proc/stat").unwrap_or_default();
        let own = fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|text| own_ticks(&text))
            .unwrap_or(0);

        Mark {
            at: Instant::now(),
            busy: busy_ticks(&stat, &self.cpus),
            own,
            processes: processes(),
            load: fs::read_to_string("/proc/loadavg")
                .ok()
                .and_then(|text| parse_load(&text)),
        }
    }

    /// The other load between two marks, on the pinned CPUs.
    pub fn report(&self, start: &Mark, end: &Mark) -> Report {
        let seconds = end.at.duration_since(start.at).as_secs_f64().max(1e-3);
        let busy = end.busy.saturating_sub(start.busy);
        let own = end.own.saturating_sub(start.own);
        let others = busy.saturating_sub(own) as f64 / TICKS_PER_SECOND / seconds;
        let spare = self.cpus.len().saturating_sub(1) as f64;
        let mut top: Vec<(String, f64)> = end
            .processes
            .iter()
            .filter_map(|(pid, (name, ticks))| {
                let earlier = start.processes.get(pid)?.1;
                let cpu = ticks.saturating_sub(earlier) as f64 / TICKS_PER_SECOND / seconds;

                (cpu >= NOTABLE).then(|| (name.clone(), cpu))
            })
            .collect();
        top.sort_by(|a, b| b.1.total_cmp(&a.1));
        top.truncate(3);

        Report {
            contended: others > spare + TOLERANCE,
            others,
            cpus: self.cpus.clone(),
            load: [start.load, end.load],
            top,
        }
    }
}

pub struct Mark {
    at: Instant,
    busy: u64,
    own: u64,
    processes: BTreeMap<u32, (String, u64)>,
    /// One-minute load average and runnable tasks.
    load: Option<(f64, u32)>,
}

pub struct Report {
    pub contended: bool,
    /// CPUs' worth of other work on the pinned CPUs.
    pub others: f64,
    pub cpus: Vec<usize>,
    pub load: [Option<(f64, u32)>; 2],
    /// Busiest other processes: name and CPUs' worth.
    pub top: Vec<(String, f64)>,
}

impl Report {
    /// One line for the footer of a contended row.
    pub fn note(&self) -> String {
        let load =
            |load: Option<(f64, u32)>| load.map_or("?".into(), |(avg, _)| format!("{avg:.2}"));
        let top: Vec<String> = self
            .top
            .iter()
            .map(|(name, share)| format!("{name} {:.0}%", share * 100.0))
            .collect();

        format!(
            "others {:.2} CPU on cpu {:?}, load {}→{}{}",
            self.others,
            self.cpus,
            load(self.load[0]),
            load(self.load[1]),
            if top.is_empty() {
                String::new()
            } else {
                format!(", busy: {}", top.join(", "))
            }
        )
    }
}

/// Busy ticks (everything but idle and iowait) summed over `cpus` in `/proc/stat` text.
fn busy_ticks(stat: &str, cpus: &[usize]) -> u64 {
    stat.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let cpu: usize = fields.next()?.strip_prefix("cpu")?.parse().ok()?;
            let ticks: Vec<u64> = fields.filter_map(|field| field.parse().ok()).collect();

            // user nice system idle iowait irq softirq steal; guest time is inside user.
            cpus.contains(&cpu).then(|| {
                let at = |index: usize| ticks.get(index).copied().unwrap_or(0);
                at(0) + at(1) + at(2) + at(5) + at(6) + at(7)
            })
        })
        .sum()
}

/// `(name, utime + stime)` from a `/proc/PID/stat` line; the name may hold spaces and brackets.
fn process_ticks(stat: &str) -> Option<(String, u64)> {
    let (open, close) = (stat.find('(')?, stat.rfind(')')?);
    let fields: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    // After the name: state is field 3, so utime and stime are the 12th and 13th words.
    let ticks = |index: usize| fields.get(index)?.parse::<u64>().ok();

    Some((stat[open + 1..close].to_owned(), ticks(11)? + ticks(12)?))
}

/// This process's own and reaped children's CPU ticks.
fn own_ticks(stat: &str) -> Option<u64> {
    let close = stat.rfind(')')?;
    let fields: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    let ticks = |index: usize| fields.get(index)?.parse::<u64>().ok();

    Some(ticks(11)? + ticks(12)? + ticks(13)? + ticks(14)?)
}

fn processes() -> BTreeMap<u32, (String, u64)> {
    let own = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else {
        return BTreeMap::new();
    };

    entries
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let stat = fs::read_to_string(entry.path().join("stat")).ok()?;

            (pid != own).then(|| process_ticks(&stat).map(|process| (pid, process)))?
        })
        .collect()
}

/// One-minute average and runnable count of `/proc/loadavg` (`0.52 0.58 0.59 2/345 12345`).
fn parse_load(text: &str) -> Option<(f64, u32)> {
    let mut fields = text.split_whitespace();
    let average = fields.next()?.parse().ok()?;
    let runnable = fields.nth(2)?.split('/').next()?.parse().ok()?;

    Some((average, runnable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_parse_as_lists_or_keywords() {
        assert_eq!(parse_pin("auto"), Ok(Pin::Auto));
        assert_eq!(parse_pin("off"), Ok(Pin::Off));
        assert_eq!(parse_pin("6,2-3"), Ok(Pin::List(vec![2, 3, 6])));
        assert!(parse_pin("3-1").is_err() && parse_pin("x").is_err());
    }

    #[test]
    fn auto_pins_one_cpu_and_off_pins_none() {
        let guard = Guard::new(&Pin::Auto);
        assert!(guard.cpus.len() == 1 || guard.pin_argument().is_none());
        assert_eq!(
            guard.pin_argument().is_some(),
            guard.cpus.len() == 1 && allowed_cpus().len() > 1
        );
        assert_eq!(Guard::new(&Pin::Off).pin_argument(), None);
        assert_eq!(
            Guard::new(&Pin::List(vec![2, 3])).pin_argument().as_deref(),
            Some("2,3")
        );
    }

    #[test]
    fn proc_text_parses() {
        let stat = "cpu  9 9 9 9 9 9 9 9\ncpu0 10 0 5 100 7 1 2 0 0 0\ncpu1 1 1 1 1 1 1 1 1\n";
        assert_eq!(busy_ticks(stat, &[0]), 18);
        assert_eq!(busy_ticks(stat, &[0, 1]), 18 + 6);
        let process = "42 (my (odd) app) S 1 2 3 4 5 6 7 8 9 10 30 40 50 60 20 0 1 0 0";
        assert_eq!(process_ticks(process), Some(("my (odd) app".into(), 70)));
        assert_eq!(own_ticks(process), Some(180));
        assert_eq!(parse_load("0.52 0.58 0.59 2/345 12345\n"), Some((0.52, 2)));
    }

    #[test]
    fn load_beyond_the_spare_capacity_is_contended() {
        let guard = Guard {
            cpus: vec![3],
            pinned: true,
        };
        let at = Instant::now();
        let mark = |busy, own| Mark {
            at,
            busy,
            own,
            processes: BTreeMap::new(),
            load: None,
        };
        let mut end = mark(40, 10);
        end.at += std::time::Duration::from_secs(1);
        // 30 ticks of other work in one second on the one pinned CPU: 0.3 CPU.
        let report = guard.report(&mark(0, 0), &end);
        assert!(report.contended && (report.others - 0.3).abs() < 1e-9);
        let mut quiet = mark(12, 10);
        quiet.at += std::time::Duration::from_secs(1);
        assert!(!guard.report(&mark(0, 0), &quiet).contended);
        // A four-CPU set has three spare CPUs, so the same load fits.
        let wide = Guard {
            cpus: vec![0, 1, 2, 3],
            pinned: true,
        };
        assert!(!wide.report(&mark(0, 0), &end).contended);
    }
}
