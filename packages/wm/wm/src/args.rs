use crate::{backend, xwayland};
use std::path::PathBuf;
use wm_core::config::DEFAULT_CONFIG;

pub struct Options {
    pub trace_events: usize,
    pub xkeys: xwayland::Keys,
    pub xmode: xwayland::Mode,
    pub refresh: u32,
    pub name: Option<String>,
    pub config: Option<PathBuf>,
    pub greeter: Option<PathBuf>,
    pub size: (i32, i32),
    /// `--size` was given; otherwise nested picks a size from the host output.
    pub size_given: bool,
    /// `--outputs N`: headless outputs, each `size`, side by side.
    pub outputs: usize,
    pub path: Option<PathBuf>,
    pub dump: Option<PathBuf>,
    pub backend: String,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
    pub modifier: u32,
    pub kms_options: backend::kms::Options,
    pub renderer: crate::gpu::Selection,
    pub gpu_retry: crate::gpu::lost::Retry,
    pub render_threads: usize,
    /// Fake plane caps for the headless plane planner (`--planes`).
    pub planes: Option<crate::render::planes::PlaneModel>,
    pub check: bool,
}

pub fn pixel_pool(count: usize) -> std::io::Result<Option<stilra_sys::pool::Pool>> {
    (count > 1)
        .then(|| stilra_sys::pool::Pool::new(count))
        .transpose()
}

pub fn stall_watchdog(
    backend: &str,
    scale: u32,
) -> std::io::Result<Option<stilra_sys::event::StallWatchdog>> {
    let micros = match backend {
        "kms" => 10_000_000,
        "headless" if std::env::var_os("WM_TEST_STALL_WATCHDOG").is_some() => 1_000_000,
        _ => return Ok(None),
    };

    let watchdog = stilra_sys::event::StallWatchdog::new(micros / scale)?;

    // Cover VT acquisition on KMS. Headless starts timing at the first event.
    if backend == "kms" {
        watchdog.restart();
    }

    Ok(Some(watchdog))
}

/// Test time scale; only the headless backend honors it.
pub fn time_scale(backend: &str) -> u32 {
    if backend == "headless" {
        stilra_os::time::scale()
    } else {
        1
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub fn parse() -> Result<Option<Options>, Box<dyn std::error::Error>> {
    let mut trace_events = 1 << 18;
    let mut xkeys = xwayland::Keys::default();
    let mut xmode = xwayland::Mode::default();
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let mut render_threads = (cores / 2).clamp(1, 8);
    let mut renderer = crate::gpu::Selection::default();
    let mut gpu_retry = crate::gpu::lost::Retry::default();
    let mut planes = None;
    let mut refresh = 120u32;
    let mut name = None;
    let mut config = None;
    let mut greeter = None;
    let mut size = (1920, 1080);
    let mut size_given = false;
    let mut outputs = 1;
    let mut path = None;
    let mut dump = None;
    let mut backend = "headless".to_string();
    let mut terminal = std::env::var("WM_TERMINAL").ok();
    let mut launcher = std::env::var("WM_LAUNCHER").ok();
    let mut modifier = wm_core::keymap::SUPER;
    let mut kms_options = backend::kms::Options::default();
    let mut args = std::env::args().skip(1).peekable();
    let mut check = false;

    while let Some(k) = args.next() {
        if k == "--default-config" {
            print!("{DEFAULT_CONFIG}");
            return Ok(None);
        }

        if matches!(k.as_str(), "--check-config" | "--check") {
            check = true;

            if args.peek().is_some_and(|p| !p.starts_with("--")) {
                config = args.next().map(PathBuf::from);
            }

            continue;
        }

        if k == "--dry-run" {
            kms_options.dry = true;
            continue;
        }

        let v = args.next().ok_or("missing option value")?;

        match k.as_str() {
            "--config" => config = Some(PathBuf::from(v)),
            "--greeter" if PathBuf::from(&v).is_absolute() => greeter = Some(PathBuf::from(v)),
            "--kms-snapshot" => kms_options.snapshot = Some(v.into()),
            "--card" => kms_options.card = Some(v.into()),
            "--output" => kms_options.output = Some(v),
            "--mode" => kms_options.mode = Some(v),
            "--vrr" => kms_options.vrr = Some(v),
            "--hdr" => {
                let on = match v.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err("expected --hdr off|on".into()),
                };

                kms_options.hdr = on;
                kms_options.hdr_flag = Some(on);
            }
            "--xwayland-keys" => xkeys = v.parse()?,
            "--xwayland" => xmode = v.parse()?,
            "--trace-events" => trace_events = v.parse()?,
            "--renderer" => renderer = v.parse()?,
            "--gpu-retry" => gpu_retry = v.parse()?,
            "--planes" => planes = Some(v.parse()?),
            "--kms-fake" => kms_options.fake = Some(v.parse()?),
            "--scanout" => {
                kms_options.scanout = match v.as_str() {
                    "auto" => true,
                    "off" => false,
                    _ => return Err("expected --scanout auto|off".into()),
                }
            }
            "--render-threads" => render_threads = v.parse::<std::num::NonZeroUsize>()?.get(),
            "--refresh" => {
                refresh = v.parse()?;

                if !(1..=1000).contains(&refresh) {
                    return Err("refresh must be 1..1000 Hz".into());
                }
            }
            "--socket" => {
                if std::path::Path::new(&v).file_name() != Some(v.as_ref()) || v.is_empty() {
                    return Err("expected socket basename".into());
                }

                name = Some(v)
            }
            "--size" => {
                let (w, h) = v.split_once('x').ok_or("expected WxH")?;
                size = (w.parse()?, h.parse()?);
                size_given = true;

                if !(5..=8192).contains(&size.0) || !(5..=8192).contains(&size.1) {
                    return Err("invalid size".into());
                }
            }
            "--outputs" => {
                outputs = v.parse()?;

                if !(1..=8).contains(&outputs) {
                    return Err("--outputs takes 1 to 8".into());
                }
            }
            "--trace" => path = Some(PathBuf::from(v)),
            "--dump" => dump = Some(PathBuf::from(v)),
            "--terminal" => terminal = Some(v),
            "--launcher" => launcher = Some(v),
            "--mod" => {
                modifier = match v.as_str() {
                    "alt" => wm_core::keymap::ALT,
                    "super" => wm_core::keymap::SUPER,
                    _ => return Err("unknown modifier".into()),
                }
            }
            "--backend" => backend = v,
            _ => return Err(format!("unknown option {k}").into()),
        }
    }

    if !matches!(backend.as_str(), "headless" | "nested" | "kms") {
        return Err("backend unavailable".into());
    }

    if outputs > 1 && backend == "kms" {
        return Err("--outputs needs the headless or nested backend".into());
    }

    if planes.is_some() && backend != "headless" {
        return Err("--planes needs the headless backend".into());
    }

    if kms_options.fake.is_some() && planes.is_none() {
        return Err("--kms-fake needs --planes".into());
    }

    if kms_options.scanout && backend != "kms" {
        return Err("--scanout needs the kms backend".into());
    }

    if greeter.is_some() {
        if backend == "nested" || check {
            return Err("--greeter requires headless or kms".into());
        }

        xmode = xwayland::Mode::Off;
        terminal = Some(String::new());
        launcher = Some(String::new());
    }

    Ok(Some(Options {
        trace_events,
        xkeys,
        xmode,
        refresh,
        name,
        config,
        greeter,
        size,
        size_given,
        outputs,
        path,
        dump,
        backend,
        terminal,
        launcher,
        modifier,
        kms_options,
        renderer,
        gpu_retry,
        render_threads,
        planes,
        check,
    }))
}

/// Output refresh in mHz: the KMS mode, headless `--refresh`, else 60 Hz.
pub fn refresh_mhz(plan: Option<&backend::kms::Plan>, backend: &str, refresh: u32) -> i32 {
    match plan {
        Some(plan) => plan.refresh_mhz(),
        None if backend == "headless" => (refresh * 1000) as i32,
        None => 60_000,
    }
}
