//! `bench-files --thumbnails`: cold and warm thumbnail fill on private, software-rendered
//! outputs (port of scripts/bench/bench_files_thumbnails.py and files_thumbnail_flow.py).

use super::files_run::{Setup, config, crop};
use super::images::{flat_jpeg, sample_png};
use super::number;
use super::{files_run, wait_re};
use crate::common::Result;
use crate::common::json::Json;
use crate::frame::Ppm;
use crate::proc::{cpu_time, sample};
use crate::stage::public::{counters, sha256, stats, tempdir, text};
use std::fs;
use std::path::Path;
use std::time::Duration;

const SIZES: [&str; 2] = ["1920x1080", "5120x1440"];
const COUNT: usize = 48;
const IDLE_SECONDS: f64 = 0.2;

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// One cold or warm run: the settled frame and its report fields.
struct Measured {
    image: Ppm,
    report: Vec<(String, Json)>,
    samples: Vec<f64>,
}

fn measure(
    release: &Path,
    size: &str,
    source: &Path,
    cache: &Path,
    warm: bool,
) -> Result<Measured> {
    let mut setup = Setup::new(size);
    setup.config = config() + "files {\n    view = grid\n}\n";
    setup.app_env = vec![("XDG_CACHE_HOME".to_owned(), cache.display().to_string())];
    setup.start_path = Some(source);
    let mut run = files_run::start(release, &setup, |_| Ok(()))?;
    let (app, wm) = (run.app.pid, run.session.wm_pid);
    let begin = (cpu_time(app)?, cpu_time(wm)?);
    let mut hits = Vec::new();
    let stream = run.app.stderr.as_mut().ok_or("files stderr")?;

    let fill = loop {
        let message = wait_re(stream, r"files-(thumbnail hit=|thumbnails-filled)")?;
        let elapsed: f64 = message
            .split("ns=")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
            .ok_or_else(|| format!("no ns= in {message:?}"))?;

        if message.contains("filled") {
            break elapsed;
        }

        hits.push((message.contains("hit=1"), elapsed));
    };

    if hits.len() != COUNT || hits.iter().any(|(hit, _)| *hit != warm) {
        return Err(format!(
            "thumbnail samples differ from the cache state: {hits:?}"
        ));
    }

    let cpu = (cpu_time(app)? - begin.0, cpu_time(wm)? - begin.1);
    run.line("files-thumbnails-flushed")?;
    run.line(r"files-idle timers=0\b")?;
    let idle = counters(app)?.voluntary;
    std::thread::sleep(Duration::from_secs_f64(IDLE_SECONDS));
    let wakes = (counters(app)?.voluntary - idle) as f64 / IDLE_SECONDS;
    // Capture settled pixels without interrupting the idle sample.
    let image = run.session.frame()?;
    let samples: Vec<f64> = hits.iter().map(|(_, ns)| *ns).collect();
    let rounded: Vec<f64> = samples.iter().map(|ns| round3(ns / 1e6)).collect();
    let summary = stats(&rounded);
    let quantiles = Json::Arr(vec![summary.get("p50").clone(), summary.get("p99").clone()]);
    let pss = sample(app)?.pss_kib as f64;
    let report = [
        ("size", text(size)),
        ("cache", text(if warm { "warm" } else { "cold" })),
        ("tiles", number(hits.len() as f64)),
        ("presented_fill_ms", number(round3(fill / 1e6))),
        ("worker_tile_ms_p50_p99", quantiles),
        ("client_cpu_ms", number(round3(cpu.0 as f64 / 1e6))),
        ("wm_cpu_ms", number(round3(cpu.1 as f64 / 1e6))),
        ("gpu_ms", number(0.0)),
        ("client_pss_kib", number(pss)),
        ("idle_switches_per_sec", number(wakes)),
    ]
    .map(|(key, value)| (key.to_owned(), value))
    .to_vec();

    Ok(Measured {
        image,
        report,
        samples,
    })
}

/// The photo cells of the grid: Files centers 144x108 previews with 8 px padding and a 50 px
/// caption; the remaining cells hold text placeholders.
fn grid_pixels(frame: &Ppm) -> Result<Vec<u8>> {
    let (border, sidebar, header) = (2, 240, 52);
    let (cell_width, cell_height) = (160, 174);
    let width = frame.width - 2 * border - sidebar;
    let columns = width / cell_width;
    let left = border + sidebar + (width - columns * cell_width) / 2;
    let top = border + header;
    let (rows, remainder) = (COUNT / columns, COUNT % columns);
    let mut pixels = crop(frame, left, top, columns * cell_width, rows * cell_height)?;

    if remainder > 0 {
        let part = crop(
            frame,
            left,
            top + rows * cell_height,
            remainder * cell_width,
            cell_height,
        )?;
        pixels.extend(part);
    }

    Ok(pixels)
}

/// Print one JSON line per cold and warm run.
pub fn thumbnail_bench(release: &Path, suite_size: Option<&str>) -> Result<()> {
    for report in reports(release, suite_size)? {
        println!("{}", report.write());
    }

    Ok(())
}

/// The reports of every size, cold then warm.
pub fn reports(release: &Path, suite_size: Option<&str>) -> Result<Vec<Json>> {
    let root = tempdir("files-thumb-bench")?;
    let result = bench_in(release, &root, suite_size);
    let _ = fs::remove_dir_all(&root);

    result
}

fn bench_in(release: &Path, root: &Path, suite_size: Option<&str>) -> Result<Vec<Json>> {
    let mut reports = Vec::new();
    let error = |e: std::io::Error| e.to_string();
    let source = root.join("photos");
    fs::create_dir(&source).map_err(error)?;
    let (png, jpeg) = (sample_png(), flat_jpeg(6000, 4000));

    for index in 0..COUNT {
        let (image, extension) = if index % 2 == 0 {
            (&png, "png")
        } else {
            (&jpeg, "jpg")
        };
        fs::write(source.join(format!("tile-{index:03}.{extension}")), image).map_err(error)?;
    }

    if suite_size.is_some() {
        for index in 0..10_000 - COUNT {
            fs::File::create(source.join(format!("z-text-{index:05}.txt"))).map_err(error)?;
        }
    }

    let sizes: Vec<&str> = suite_size.map_or(SIZES.to_vec(), |size| vec![size]);

    for size in sizes {
        let cache = root.join(size);
        let cold = measure(release, size, &source, &cache, false)?;
        let warm = measure(release, size, &source, &cache, true)?;
        let pixels = grid_pixels(&cold.image)?;

        if pixels != grid_pixels(&warm.image)? {
            return Err(format!("{size}: cold and warm grids differ"));
        }

        let checksum = sha256(&pixels);

        for measured in [cold, warm] {
            let mut report = measured.report;

            if suite_size.is_some() {
                report.push((
                    "samples".to_owned(),
                    Json::Arr(measured.samples.into_iter().map(number).collect()),
                ));
                report.push(("checksum".to_owned(), text(&checksum)));
            }

            reports.push(Json::Obj(report));
        }
    }

    Ok(reports)
}
