//! `bench-files --during-copy`: navigating a 10,000-entry folder with and without a running
//! gigabyte copy (port of the copy half of scripts/bench/bench-files and files_ops_flow.py).

use super::deadline::Deadline;
use super::files::median_low;
use super::files_run::{FilesRun, Setup, start};
use super::{millis, number};
use crate::common::Result;
use crate::common::json::Json;
use crate::proc::{cpu_time, sample};
use crate::stage::public::{obj, tempdir, text};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const ENTRIES: usize = 10_000;
const PAYLOAD_BYTES: u64 = 1024 * 1024 * 1024;
const FLOATING: &str = "app files {\n    floating = yes\n}\n";

/// Destination and listing folders plus the payload as a hard link of `payload`.
pub fn prepare_copy(home: &Path, payload: &Path) -> Result<()> {
    let error = |e: std::io::Error| e.to_string();
    fs::create_dir(home.join("destination")).map_err(error)?;
    fs::create_dir(home.join("listing")).map_err(error)?;
    fs::hard_link(payload, home.join("payload")).map_err(error)?;

    for index in 0..ENTRIES {
        fs::File::create(home.join("listing").join(format!("item-{index:05}"))).map_err(error)?;
    }

    Ok(())
}

pub fn done(run: &mut FilesRun, operation: &str) -> Result<()> {
    let expected = format!("files-op-done kind={operation} status=ok");

    run.until(&expected, |line| line.contains(&expected))?;

    Ok(())
}

/// Drive the listing change, with a copy in flight when `copying`.
fn navigate_during_copy(run: &mut FilesRun, copying: bool) -> Result<String> {
    let keys = ["Down", "Down", "Down", "Ctrl+c", "Up", "Up", "Return"];
    run.session.send(&keys)?;
    run.line(r"files-listed n=0\b")?;

    if copying {
        run.session.send(&["Ctrl+v"])?;
        run.line("files-op-start kind=copy")?;
    }

    run.session.send(&["Alt+Up"])?;
    let parent = run.line(r"files-listed n=3\b|files-op-done kind=copy")?;

    if !parent.contains("files-listed") {
        return Err(format!("copy finished before the parent listing: {parent}"));
    }

    run.session.send(&["Down", "Down", "Return"])?;
    let expected = format!("files-listed n={ENTRIES} ");
    let result = run.until(&expected, |line| {
        line.contains(&expected) || line.contains("files-op-done kind=copy")
    })?;

    if !result.contains(&expected) {
        return Err(format!("copy finished before the listing: {result}"));
    }

    Ok(result)
}

/// A payload of random 8 MiB blocks ending in `tail`.
fn write_payload(path: &Path) -> Result<()> {
    let error = |e: std::io::Error| e.to_string();
    let mut block = vec![0_u8; 8 * 1024 * 1024];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut block))
        .map_err(error)?;
    let mut stream = fs::File::create(path).map_err(error)?;

    for _ in 0..128 {
        stream.write_all(&block).map_err(error)?;
    }

    stream.seek(SeekFrom::End(-4)).map_err(error)?;

    stream.write_all(b"tail").map_err(error)
}

fn check_copy(run: &FilesRun) -> Result<()> {
    let destination = run.home.join("destination/payload");
    let error = |e: std::io::Error| e.to_string();

    if fs::metadata(&destination).map_err(error)?.len() != PAYLOAD_BYTES {
        return Err("copied payload has the wrong size".into());
    }

    let mut stream = fs::File::open(&destination).map_err(error)?;
    let mut tail = Vec::new();
    stream.seek(SeekFrom::End(-4)).map_err(error)?;
    stream.read_to_end(&mut tail).map_err(error)?;

    if tail != b"tail" {
        return Err("copied payload lost its tail".into());
    }

    Ok(())
}

fn measure_copy(release: &Path, size: &str, floating: bool, payload: &Path) -> Result<()> {
    let pairs: usize = std::env::var("WM_FILES_BENCH_PAIRS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    let modes = ["baseline", "during-copy"];
    let mut results: Vec<Vec<[f64; 4]>> = vec![Vec::new(), Vec::new()];

    for pair in 0..pairs {
        let order: Vec<usize> = if pair % 2 == 0 {
            vec![0, 1]
        } else {
            vec![1, 0]
        };

        for mode in order {
            let _deadline = Deadline::arm(40, "files benchmark");
            let mut setup = Setup::new(size);
            setup.wm_config = if floating { FLOATING } else { "" };
            let mut run = start(release, &setup, |home| prepare_copy(home, payload))?;
            let copying = mode == 1;
            run.line("files-ready")?;
            let (app, wm) = (run.app.pid, run.session.wm_pid);
            let (app_start, wm_start) = (cpu_time(app)?, cpu_time(wm)?);
            let elapsed = millis(&navigate_during_copy(&mut run, copying)?)?;
            let app_cpu = (cpu_time(app)? - app_start) as f64 / 1e6;
            let wm_cpu = (cpu_time(wm)? - wm_start) as f64 / 1e6;
            let memory = sample(app)?.pss_kib as f64;
            results[mode].push([elapsed, app_cpu, wm_cpu, memory]);

            if copying {
                done(&mut run, "copy")?;
                check_copy(&run)?;
            }
        }
    }

    let files_bytes = fs::metadata(release.join("files"))
        .map_err(|e| e.to_string())?
        .len();

    for (mode, rows) in modes.iter().zip(&results) {
        let column = |at: usize| -> Vec<f64> { rows.iter().map(|row| row[at]).collect() };
        let latency = column(0);
        let max = latency.iter().copied().fold(f64::MIN, f64::max);
        let round3 = |v: f64| (v * 1000.0).round() / 1000.0;
        let report = obj(vec![
            ("output", text(size)),
            ("workload", text(mode)),
            (
                "samples_ms",
                Json::Arr(latency.iter().copied().map(number).collect()),
            ),
            ("p50_ms", number(median_low(&latency))),
            ("p99_ms", number(max)),
            ("app_cpu_p50_ms", number(round3(median_low(&column(1))))),
            ("wm_cpu_p50_ms", number(round3(median_low(&column(2))))),
            ("pss_p50_kib", number(median_low(&column(3)))),
            ("files_bytes", number(files_bytes as f64)),
        ]);
        println!("{}", report.write());
    }

    Ok(())
}

pub fn during_copy(release: &Path) -> Result<()> {
    let directory = tempdir("files-copy-bench")?;
    let payload = directory.join("payload");
    let result = write_payload(&payload)
        .and_then(|()| measure_copy(release, "1920x1080", true, &payload))
        .and_then(|()| measure_copy(release, "5120x1440", false, &payload));
    let _ = fs::remove_dir_all(&directory);

    result
}
