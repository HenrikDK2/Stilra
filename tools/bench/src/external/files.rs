//! `bench-files`: browsing a 10,000-entry directory on two headless outputs
//! (port of scripts/bench/bench-files).

use super::clock::monotonic_ns;
use super::deadline::Deadline;
use super::files_run::{FilesRun, Setup, crop, start};
use super::{millis, number};
use crate::common::Result;
use crate::common::json::Json;
use crate::proc::{cpu_time, sample};
use crate::stage::public::{obj, sha256, text};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

const ENTRIES: usize = 10_000;
const TIMESTAMP: u64 = 1_700_000_000;
const FLOATING: &str = "app files {\n    floating = yes\n}\n";
const IDLE: &str = r"files-idle timers=0\b";
pub const MODES: [&str; 4] = ["redraw", "copy", "reuse", "viewport"];

pub fn prepare(home: &Path) -> Result<()> {
    let directory = home.join("folder");
    fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let when = std::time::UNIX_EPOCH + Duration::from_secs(TIMESTAMP);

    for index in 0..ENTRIES {
        let file = fs::File::create(directory.join(format!("item-{index:05}.txt")))
            .map_err(|e| e.to_string())?;
        file.set_modified(when).map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Scheduler runtime of every thread, by thread id: (name, ns).
type Threads = BTreeMap<String, (String, i64)>;

fn thread_time(pid: u32) -> Result<Threads> {
    let mut threads = BTreeMap::new();
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| e.to_string())?;

    for entry in tasks.flatten() {
        let path = entry.path();
        let (Ok(name), Ok(stat)) = (
            fs::read_to_string(path.join("comm")),
            fs::read_to_string(path.join("schedstat")),
        ) else {
            continue;
        };
        let ns = stat.split_whitespace().next().and_then(|v| v.parse().ok());
        threads.insert(
            entry.file_name().to_string_lossy().into_owned(),
            (name.trim().to_owned(), ns.unwrap_or(0)),
        );
    }

    Ok(threads)
}

pub fn median_low(values: &[f64]) -> f64 {
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);

    ordered[(ordered.len() - 1) / 2]
}

fn maximum(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::MIN, f64::max)
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn cpu_ms(pid: u32, before: u64) -> Result<f64> {
    Ok((cpu_time(pid)? - before) as f64 / 1e6)
}

/// Digits after `scroll=` of a frame line.
fn scroll_of(frame: &str) -> Option<&str> {
    let rest = frame.split("files-frame n=10000 scroll=").nth(1)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());

    Some(&rest[..end])
}

/// What one `measure` collected.
pub struct Outcome {
    pub checksum: Option<String>,
    pub report: Json,
}

/// Per-scroll samples: input to frame ms, input to present ns, client and compositor CPU ms.
#[derive(Default)]
struct Scrolls {
    scroll: Vec<f64>,
    present: Vec<f64>,
    client: Vec<f64>,
    compositor: Vec<f64>,
    checksum: Option<String>,
}

fn arr(values: &[f64]) -> Json {
    Json::Arr(values.iter().copied().map(number).collect())
}

fn scroll_down(
    run: &mut FilesRun,
    size: &str,
    mode: &str,
    count: usize,
    pixels: bool,
) -> Result<Scrolls> {
    let (app, wm) = (run.app.pid, run.session.wm_pid);
    let (width, height) = super::size_of(size)?;
    let at = [("WM_BENCH_SIZE", size)];
    let (x, y) = ((width / 2).to_string(), (height / 2).to_string());
    run.session.run_tool(&["pointer", "move", &x, &y], &at)?;
    let mut out = Scrolls::default();
    let mut offset = 0_u64;

    for index in 0..count {
        let previous = cpu_time(wm)?;
        let app_previous = cpu_time(app)?;
        let begun = monotonic_ns();
        run.session.run_tool(&["pointer", "scroll", "down"], &at)?;
        // Late metadata or hover repaints can repeat the previous scroll offset.
        let skip = offset.to_string();
        let frame = run.until("a scrolled files-frame", |line| {
            scroll_of(line)
                .is_some_and(|d| d.starts_with(|c| ('1'..='9').contains(&c)) && d != skip)
        })?;
        let position: u64 = scroll_of(&frame).and_then(|d| d.parse().ok()).unwrap_or(0);

        if position <= offset {
            return Err(format!(
                "scroll did not advance: {size} {mode} {position} {offset}"
            ));
        }

        offset = position;
        out.scroll.push(millis(&frame)?);
        run.line("files-presented")?;
        out.present.push((monotonic_ns() - begun) as f64);
        out.client.push(cpu_ms(app, app_previous)?);
        out.compositor.push(cpu_ms(wm, previous)?);

        if pixels && index == 0 {
            let image = run.session.frame()?;
            let region = crop(&image, width / 2 - 200, height / 2 - 200, 400, 400)?;
            out.checksum = Some(sha256(&region));
        }
    }

    Ok(out)
}

/// CPU ms per thread name over the navigation; a later thread of the same name wins.
fn lanes(before: &Threads, after: &Threads) -> Json {
    let mut lanes: Vec<(String, Json)> = Vec::new();

    for (tid, (name, end)) in after {
        let start = before.get(tid).map_or(0, |(_, ns)| *ns);
        let value = number(round3((end - start) as f64 / 1e6));

        match lanes.iter_mut().find(|(key, _)| key == name) {
            Some(slot) => slot.1 = value,
            None => lanes.push((name.clone(), value)),
        }
    }

    Json::Obj(lanes)
}

pub fn measure(
    release: &Path,
    size: &str,
    floating: bool,
    mode: &str,
    check_pixels: bool,
    suite_samples: Option<usize>,
) -> Result<Outcome> {
    let mut setup = Setup::new(size);
    setup.wm_config = if floating { FLOATING } else { "" };
    setup.app_env = vec![("WM_FILES_SCROLL".to_owned(), mode.to_owned())];
    let mut run = start(release, &setup, prepare)?;
    let app = run.app.pid;
    let home_frame = run.line(r"files-frame n=1\b")?;
    let startup = millis(&run.line("files-ready")?)?;
    run.line(IDLE)?;
    let home = sample(app)?;
    let before = thread_time(app)?;
    run.session.send(&["Down", "Return"])?;
    let navigate = millis(&run.line(r"files-listed n=10000\b")?)?;
    let metadata = millis(&run.line(r"files-metadata n=10000\b")?)?;
    let after = thread_time(app)?;
    run.line(IDLE)?;
    let count = suite_samples.unwrap_or(24);
    let scrolls = scroll_down(&mut run, size, mode, count, check_pixels)?;
    run.line(IDLE)?;
    let listing = sample(app)?;
    let mut typing = Vec::new();

    for _ in 0..4 {
        run.session.send(&["9"])?;
        typing.push(millis(&run.line("files-filter")?)?);
        run.line("files-presented")?;
    }

    run.line(IDLE)?;
    let idle = sample(app)?;
    std::thread::sleep(Duration::from_secs(2));
    let wakeups = (sample(app)?.voluntary - idle.voluntary) as f64;
    let checksum = scrolls.checksum.clone();

    if suite_samples.is_some() {
        let report = obj(vec![
            ("size", text(size)),
            ("mode", text(mode)),
            ("scroll", arr(&scrolls.scroll)),
            ("present", arr(&scrolls.present)),
            ("cpu", arr(&scrolls.client)),
            ("wm_cpu", arr(&scrolls.compositor)),
            ("checksum", checksum.as_deref().map_or(Json::Null, text)),
            ("pss", number(listing.pss_kib as f64)),
            ("rss", number(listing.rss_kib as f64)),
            ("wakeups", number(wakeups)),
        ]);

        return Ok(Outcome { checksum, report });
    }

    let window = home_frame
        .split("size=")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .ok_or("files-frame has no size=")?;
    let report = obj(vec![
        ("output", text(size)),
        ("mode", text(mode)),
        ("window", text(window)),
        ("start_ms", number(startup)),
        ("navigate_10k_ms", number(navigate)),
        ("metadata_10k_ms", number(metadata)),
        ("scroll_p50_ms", number(median_low(&scrolls.scroll))),
        ("scroll_max_ms", number(maximum(&scrolls.scroll))),
        ("scroll_p50_cpu_ms", number(median_low(&scrolls.client))),
        ("scroll_max_cpu_ms", number(maximum(&scrolls.client))),
        (
            "wm_scroll_p50_cpu_ms",
            number(median_low(&scrolls.compositor)),
        ),
        ("filter_max_ms", number(maximum(&typing))),
        ("idle_wakeups", number(wakeups / 2.0)),
        ("pss_home_kib", number(home.pss_kib as f64)),
        ("pss_10k_kib", number(listing.pss_kib as f64)),
        ("navigation_lane_cpu_ms", lanes(&before, &after)),
    ]);

    Ok(Outcome { checksum, report })
}

/// The default loop: every mode on both outputs, pixels checked on the first pair.
pub fn sweep(release: &Path) -> Result<()> {
    let pairs: usize = std::env::var("WM_FILES_BENCH_PAIRS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);

    for pair in 0..pairs {
        for (output, floating) in [("1920x1080", true), ("5120x1440", false)] {
            let first = pair % MODES.len();
            let mut order: Vec<&str> = MODES[first..]
                .iter()
                .chain(&MODES[..first])
                .copied()
                .collect();

            if pair % 2 == 1 {
                order.reverse();
            }

            let mut sums = Vec::new();

            for mode in order {
                let _deadline = Deadline::arm(40, "files benchmark");
                let outcome = measure(release, output, floating, mode, pair == 0, None)?;
                println!("{}", outcome.report.write());
                sums.push(outcome.checksum);
            }

            if sums.iter().any(|sum| *sum != sums[0]) {
                return Err(format!("{output}: pixels differ by mode: {sums:?}"));
            }
        }
    }

    Ok(())
}

/// `--suite SIZE MODE COUNT`: one report line for the stage-2 adapter.
pub fn suite(release: &Path, size: &str, mode: &str, count: usize) -> Result<Json> {
    let _deadline = Deadline::arm(40, "files benchmark");

    Ok(measure(release, size, size == "1920x1080", mode, true, Some(count))?.report)
}

/// `bench-files RELEASE [--suite SIZE MODE COUNT | --thumbnails [SIZE] | --during-copy]`.
pub fn run(args: &[String]) -> std::process::ExitCode {
    crate::common::finish(body(args))
}

fn body(args: &[String]) -> Result<()> {
    let release = Path::new(args.first().ok_or("usage: bench-files RELEASE [flags]")?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let rest = &args[1..];

    if rest.first().map(String::as_str) == Some("--suite") {
        let [_, size, mode, count] = rest else {
            return Err("usage: bench-files RELEASE --suite SIZE MODE COUNT".into());
        };

        let count = count
            .parse()
            .map_err(|_| format!("bad sample count {count:?}"))?;
        println!("{}", suite(&release, size, mode, count)?.write());

        return Ok(());
    }

    if rest.first().map(String::as_str) == Some("--thumbnails") {
        let _deadline = Deadline::arm(120, "files benchmark");

        return super::thumbs::thumbnail_bench(&release, rest.get(1).map(String::as_str));
    }

    if rest.iter().any(|arg| arg == "--during-copy") {
        return super::files_copy::during_copy(&release);
    }

    sweep(&release)
}
