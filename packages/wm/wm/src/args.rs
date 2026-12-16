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
    /// `--outputs N`: headless outputs, each `size`, side by side.
    pub outputs: usize,
    pub path: Option<PathBuf>,
    pub dump: Option<PathBuf>,
    pub backend: String,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
    pub modifier: wm_core::keymap::Mods,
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
        "headless" if stilra_sys::test_var!("WM_TEST_STALL_WATCHDOG").is_some() => 1_000_000,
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

type ParseResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

impl Options {
    fn defaults() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);

        Self {
            trace_events: 1 << 18,
            xkeys: xwayland::Keys::default(),
            xmode: xwayland::Mode::default(),
            refresh: 120,
            name: None,
            config: None,
            greeter: None,
            size: (1920, 1080),
            outputs: 1,
            path: None,
            dump: None,
            backend: "headless".to_string(),
            terminal: std::env::var("WM_TERMINAL").ok(),
            launcher: std::env::var("WM_LAUNCHER").ok(),
            modifier: wm_core::keymap::Mods::SUPER,
            kms_options: backend::kms::Options::default(),
            renderer: crate::gpu::Selection::default(),
            gpu_retry: crate::gpu::lost::Retry::default(),
            render_threads: (cores / 2).clamp(1, 8),
            planes: None,
            check: false,
        }
    }

    /// Applies one `--option value` pair.
    fn set(&mut self, key: &str, v: String) -> ParseResult {
        match key {
            "--config" => self.config = Some(PathBuf::from(v)),
            "--greeter" if PathBuf::from(&v).is_absolute() => self.greeter = Some(PathBuf::from(v)),
            "--kms-snapshot" => self.kms_options.snapshot = Some(v.into()),
            "--card" => self.kms_options.card = Some(v.into()),
            "--output" => self.kms_options.output = Some(v),
            "--mode" => self.kms_options.mode = Some(v),
            "--vrr" => self.kms_options.vrr = Some(v),
            "--hdr" => {
                let on = match v.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err("expected --hdr off|on".into()),
                };

                self.kms_options.hdr = on;
                self.kms_options.hdr_flag = Some(on);
            }
            "--xwayland-keys" => self.xkeys = v.parse()?,
            "--xwayland" => self.xmode = v.parse()?,
            "--trace-events" => self.trace_events = v.parse()?,
            "--renderer" => self.renderer = v.parse()?,
            "--gpu-retry" => self.gpu_retry = v.parse()?,
            "--planes" => self.planes = Some(v.parse()?),
            "--kms-fake" => self.kms_options.fake = Some(v.parse()?),
            "--scanout" => {
                self.kms_options.scanout = match v.as_str() {
                    "auto" => true,
                    "off" => false,
                    _ => return Err("expected --scanout auto|off".into()),
                }
            }
            "--render-threads" => {
                self.render_threads = v.parse::<std::num::NonZeroUsize>()?.get();
            }
            "--refresh" => {
                self.refresh = v.parse()?;

                if !(1..=1000).contains(&self.refresh) {
                    return Err("refresh must be 1..1000 Hz".into());
                }
            }
            "--socket" => {
                if std::path::Path::new(&v).file_name() != Some(v.as_ref()) || v.is_empty() {
                    return Err("expected socket basename".into());
                }

                self.name = Some(v)
            }
            "--size" => {
                let (w, h) = v.split_once('x').ok_or("expected WxH")?;
                self.size = (w.parse()?, h.parse()?);

                if !(5..=8192).contains(&self.size.0) || !(5..=8192).contains(&self.size.1) {
                    return Err("invalid size".into());
                }
            }
            "--outputs" => {
                self.outputs = v.parse()?;

                if !(1..=8).contains(&self.outputs) {
                    return Err("--outputs takes 1 to 8".into());
                }
            }
            "--trace" => self.path = Some(PathBuf::from(v)),
            "--dump" => self.dump = Some(PathBuf::from(v)),
            "--terminal" => self.terminal = Some(v),
            "--launcher" => self.launcher = Some(v),
            "--mod" => {
                self.modifier = match v.as_str() {
                    "alt" => wm_core::keymap::Mods::ALT,
                    "super" => wm_core::keymap::Mods::SUPER,
                    _ => return Err("unknown modifier".into()),
                }
            }
            "--backend" => self.backend = v,
            _ => return Err(format!("unknown option {key}").into()),
        }

        Ok(())
    }

    /// Rejects option combinations the chosen backend cannot honor, and applies the
    /// greeter's fixed settings.
    fn finish(&mut self) -> ParseResult {
        let kms = self.backend == "kms";

        if !matches!(self.backend.as_str(), "headless" | "kms") {
            return Err("backend unavailable".into());
        }

        if self.outputs > 1 && kms {
            return Err("--outputs needs the headless backend".into());
        }

        if self.planes.is_some() && self.backend != "headless" {
            return Err("--planes needs the headless backend".into());
        }

        if self.kms_options.fake.is_some() && self.planes.is_none() {
            return Err("--kms-fake needs --planes".into());
        }

        if self.kms_options.scanout && !kms {
            return Err("--scanout needs the kms backend".into());
        }

        if self.greeter.is_some() {
            if self.check {
                return Err("--greeter requires headless or kms".into());
            }

            self.xmode = xwayland::Mode::Off;
            self.terminal = Some(String::new());
            self.launcher = Some(String::new());
        }

        Ok(())
    }
}

pub fn parse() -> ParseResult<Option<Options>> {
    let mut options = Options::defaults();
    let mut args = std::env::args().skip(1).peekable();

    while let Some(key) = args.next() {
        if key == "--default-config" {
            print!("{DEFAULT_CONFIG}");
            return Ok(None);
        }

        if matches!(key.as_str(), "--check-config" | "--check") {
            options.check = true;

            if args.peek().is_some_and(|next| !next.starts_with("--")) {
                options.config = args.next().map(PathBuf::from);
            }

            continue;
        }

        if key == "--dry-run" {
            options.kms_options.dry = true;
            continue;
        }

        let value = args.next().ok_or("missing option value")?;
        options.set(&key, value)?;
    }

    options.finish()?;

    Ok(Some(options))
}

/// Output refresh in mHz: the KMS mode, headless `--refresh`, else 60 Hz.
pub fn refresh_mhz(plan: Option<&backend::kms::Plan>, backend: &str, refresh: u32) -> i32 {
    match plan {
        Some(plan) => plan.refresh_mhz(),
        None if backend == "headless" => (refresh * 1000) as i32,
        None => 60_000,
    }
}
