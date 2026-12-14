//! Output color on private headless outputs (port of bench-output-color).

use super::flow::{Deadline, median};
use super::output_color_load::{idle, run_focus_damage, run_full_damage};
use crate::common::Result;
use crate::icc_fixture::display_p3_profile;
use crate::session::Session;
use crate::slot;
use crate::stage::resources::cpu_time;
use crate::stage::runner::tempdir;
use std::fs;
use std::path::Path;

const WORKLOAD_FULL: &str = "full";
const WORKLOAD_FOCUS: &str = "focus";
const THREADS_HDR_OFF: [u32; 1] = [1];
const THREADS_HDR_ON: [u32; 4] = [1, 2, 4, 8];
const SCENARIO_ALARM: u64 = 90;
const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
/// Config text (output tuning) and the row label it is reported under.
const TUNINGS: [(&str, &str); 3] = [
    ("output {\n vividness = 60\n}\n", "vivid"),
    ("output {\n night-temperature = 3400\n}\n", "night"),
    (
        "output {\n night-temperature = 3400\n vividness = 60\n brightness = 80\n}\n",
        "all",
    ),
];
const TABLE_HEADER: &str = concat!(
    "| HDR | Damage | Threads | p50 ms | p99 ms | CPU ms/frame |\n",
    "| --- | --- | ---: | ---: | ---: | ---: |"
);

type Tuning<'a> = Option<(&'a str, &'a str)>;

/// One configuration of a row.
struct Case<'a> {
    hdr: &'a str,
    workload: &'a str,
    threads: u32,
    tuning: Tuning<'a>,
    renderer: &'a str,
    size: &'a str,
    force_compose: bool,
}

/// Counts of the run: (frames, reported samples).
#[derive(Clone, Copy)]
struct Frames(usize, usize);

fn label(case: &Case) -> String {
    let base = match case.tuning {
        Some((_, name)) => format!("{}+{name}", case.workload),
        None => case.workload.to_owned(),
    };

    format!(
        "{base}{}",
        if case.renderer == "vulkan" {
            "@vulkan"
        } else {
            ""
        }
    )
}

/// Print median and p99 compose time and CPU per frame for one configuration.
/// Vulkan rows report the GPU-inclusive compose time.
fn measure(bin: &Path, case: &Case, Frames(frames, reported): Frames) -> Result<()> {
    let compose = "1";
    let mut env = vec![("WM_BENCH_SIZE", case.size), ("WM_BENCH_COMPOSE", compose)];

    if case.force_compose {
        env.push(("WM_BENCH_SHADOW", "1"));
    }

    let threads = case.threads.to_string();
    let args = [
        "--size",
        case.size,
        "--hdr",
        case.hdr,
        "--render-threads",
        &threads,
        "--renderer",
        case.renderer,
    ];
    let mut session = Session::start(bin, &args, &env, case.tuning.map(|(text, _)| text))?;

    let start = if case.workload == WORKLOAD_FULL {
        run_full_damage(&mut session, frames)?
    } else {
        run_focus_damage(&mut session, frames)?
    };
    let cpu_ms = (cpu_time(session.wm_pid)? - start) as f64 / (frames as f64 * 1e6);
    let events = session.finish()?;

    let key = if case.renderer == "vulkan" {
        "gpu-compose-ns"
    } else {
        "compose-ns"
    };
    let mut samples: Vec<f64> = events
        .iter()
        .filter(|row| row.first().is_some_and(|name| name == key))
        .filter_map(|row| row.get(1)?.parse::<i64>().ok())
        .map(|nanos| nanos as f64 / 1e6)
        .collect();
    samples = samples.split_off(samples.len().saturating_sub(reported));

    if samples.len() != reported {
        return Err(format!(
            "{}: {} of {reported} samples",
            label(case),
            samples.len()
        ));
    }

    let top = samples.iter().copied().fold(f64::MIN, f64::max);
    println!(
        "| {} | {} | {} | {:.3} | {top:.3} | {cpu_ms:.3} |",
        case.hdr,
        label(case),
        case.threads,
        median(&samples),
    );

    Ok(())
}

fn table(size: &str) {
    println!("Output {size}");
    println!("{TABLE_HEADER}");
}

fn full<'a>(hdr: &'a str, size: &'a str, threads: u32, tuning: Tuning<'a>) -> Case<'a> {
    Case {
        hdr,
        workload: WORKLOAD_FULL,
        threads,
        tuning,
        renderer: "software",
        size,
        force_compose: false,
    }
}

fn guarded(bin: &Path, case: &Case, frames: Frames) -> Result<()> {
    let _deadline = Deadline::arm(SCENARIO_ALARM, "headless benchmark");

    measure(bin, case, frames)
}

fn measure_icc(bin: &Path, smoke: bool, renderer: &str, threads: u32) -> Result<()> {
    let directory = tempdir("wm-bench-icc")?;
    let profile = directory.join("display.icc");
    fs::write(&profile, display_p3_profile()).map_err(|e| e.to_string())?;
    let config = format!("output {{\n icc = {}\n}}\n", profile.display());
    let frames = if smoke { Frames(6, 2) } else { Frames(36, 32) };
    let outcome = SIZES.iter().try_for_each(|size| {
        table(size);

        ["off", "on"].iter().try_for_each(|hdr| {
            let tuning = Some((config.as_str(), "icc-lut"));
            let case = Case {
                renderer,
                ..full(hdr, size, threads, tuning)
            };

            guarded(bin, &case, frames)
        })
    });
    let _ = fs::remove_dir_all(&directory);

    outcome
}

fn measure_sdr(bin: &Path, smoke: bool, renderer: &str) -> Result<()> {
    let frames = if smoke { Frames(6, 2) } else { Frames(36, 32) };
    let tunings = std::iter::once(None).chain(TUNINGS[1..].iter().map(|t| Some(*t)));
    let tunings: Vec<Tuning> = tunings.collect();

    for size in SIZES {
        table(size);

        for tuning in &tunings {
            let case = Case {
                renderer,
                force_compose: true,
                ..full("off", size, 1, *tuning)
            };

            guarded(bin, &case, frames)?;
        }
    }

    Ok(())
}

fn flags(args: &[String], allowed: &[&str]) -> Result<Vec<String>> {
    match args.iter().find(|flag| !allowed.contains(&flag.as_str())) {
        Some(flag) => Err(format!("unexpected flag {flag:?}")),
        None => Ok(args.to_vec()),
    }
}

/// Software sweep over HDR, thread counts and damage, then the tunings with HDR on.
fn sweep(bin: &Path, frames: Frames, size: &str) -> Result<()> {
    for hdr in ["off", "on"] {
        let counts: &[u32] = if hdr == "off" {
            &THREADS_HDR_OFF
        } else {
            &THREADS_HDR_ON
        };

        for threads in counts {
            for workload in [WORKLOAD_FULL, WORKLOAD_FOCUS] {
                let case = Case {
                    workload,
                    ..full(hdr, size, *threads, None)
                };

                guarded(bin, &case, frames)?;
            }
        }
    }

    for tuning in TUNINGS {
        guarded(bin, &full("on", size, 1, Some(tuning)), frames)?;
    }

    Ok(())
}

/// The vulkan, tuned and sdr-vulkan rows (one config per row, one thread).
fn single_rows(bin: &Path, mode: &str, frames: Frames, size: &str) -> Result<()> {
    let all: Vec<Tuning> = TUNINGS.iter().map(|tuning| Some(*tuning)).collect();

    let (hdr, renderer, tunings): (&str, &str, Vec<Tuning>) = match mode {
        "sdr-vulkan" => ("off", "vulkan", all[1..].to_vec()),
        "vulkan" => ("on", "vulkan", [vec![None], all].concat()),
        _ => ("on", "software", all),
    };

    for tuning in tunings {
        let case = Case {
            renderer,
            ..full(hdr, size, 1, tuning)
        };

        guarded(bin, &case, frames)?;
    }

    Ok(())
}

/// `bench-output-color BIN_DIR [idle|icc-lut|sdr|sdr-vulkan|vulkan|tuned] [--smoke ...]`.
pub fn run(bin: &Path, args: &[String]) -> Result<()> {
    slot::claim()?;
    let smoke = args.iter().any(|arg| arg == "--smoke");
    let frames = if smoke { Frames(3, 2) } else { Frames(36, 32) };
    let size = if smoke { SIZES[0] } else { SIZES[1] };
    let rest = args.get(1..).unwrap_or(&[]);
    let has = |given: &[String], name: &str| given.iter().any(|flag| flag == name);
    let renderer = |given: &[String]| {
        if has(given, "--vulkan") {
            "vulkan"
        } else {
            "software"
        }
    };

    match args.first().map(String::as_str) {
        Some("idle") if args.len() == 1 => return idle(bin),
        Some("icc-lut") => {
            let given = flags(rest, &["--smoke", "--vulkan", "--parallel"])?;
            let threads = if has(&given, "--parallel") { 4 } else { 1 };

            return measure_icc(bin, has(&given, "--smoke"), renderer(&given), threads);
        }
        Some("sdr") => {
            let given = flags(rest, &["--smoke", "--vulkan"])?;

            return measure_sdr(bin, has(&given, "--smoke"), renderer(&given));
        }
        _ => println!("{TABLE_HEADER}"),
    }

    let single = ["sdr-vulkan", "vulkan", "tuned"];

    match args.iter().find(|arg| single.contains(&arg.as_str())) {
        Some(mode) if mode == "sdr-vulkan" || args.len() == 1 => {
            single_rows(bin, mode, frames, size)
        }
        _ => sweep(bin, frames, size),
    }
}
