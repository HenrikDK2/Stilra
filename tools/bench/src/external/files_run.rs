//! A Files client on a private compositor (port of scripts/fixtures/files_app_flow.py).

use crate::client::{Pipes, Proc};
use crate::common::{Result, repo};
use crate::frame::Ppm;
use crate::session::Session;
use std::fs;
use std::path::{Path, PathBuf};

const FONT: &str = "libs/toolkit/font/tests/fixtures/NotoSans.ttf";

/// Files config of the benchmark: no panel and a bundled font.
pub fn config() -> String {
    format!(
        "panel = off\npanel {{\n    font = {}\n}}\n",
        repo::root().join(FONT).display()
    )
}

pub struct Setup<'a> {
    pub size: &'a str,
    pub config: String,
    pub wm_config: &'a str,
    pub app_env: Vec<(String, String)>,
    pub start_path: Option<&'a Path>,
}

impl<'a> Setup<'a> {
    pub fn new(size: &'a str) -> Setup<'a> {
        Setup {
            size,
            config: config(),
            wm_config: "",
            app_env: Vec::new(),
            start_path: None,
        }
    }
}

/// The running pieces: dropping kills every process and removes the scratch directory.
pub struct FilesRun {
    pub app: Proc,
    pub home: PathBuf,
    pub session: Session,
}

/// Start the compositor and the client; `prepare` fills the client's home first.
pub fn start(
    release: &Path,
    setup: &Setup,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<FilesRun> {
    let env = [("WM_BENCH_SIZE", setup.size)];
    let mut session = Session::start(
        release,
        &["--size", setup.size],
        &env,
        Some(setup.wm_config),
    )?;
    let home = session.join("home");
    fs::create_dir(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    prepare(&home)?;
    let config_path = session.join("files-config");
    fs::write(&config_path, &setup.config).map_err(|e| e.to_string())?;
    let at = |name: &str| session.join(name).display().to_string();
    let mut vars = vec![
        ("HOME".to_owned(), home.display().to_string()),
        ("XDG_CONFIG_HOME".to_owned(), at("app-config")),
        ("XDG_STATE_HOME".to_owned(), at("app-state")),
        ("XDG_DATA_HOME".to_owned(), at("app-data")),
        ("XDG_CACHE_HOME".to_owned(), at("app-cache")),
        ("WM_FILES_TRACE".to_owned(), "1".to_owned()),
    ];
    vars.extend(setup.app_env.iter().cloned());
    let mut args = vec!["--config".to_owned(), config_path.display().to_string()];

    if let Some(path) = setup.start_path {
        args.push(path.display().to_string());
    }

    let pipes = Pipes {
        stdin: false,
        stdout: true,
        stderr: true,
    };

    let app = session.spawn(&release.join("files"), &args, &vars, pipes)?;

    Ok(FilesRun { app, home, session })
}

impl FilesRun {
    /// Wait for a line of the client's trace matching `pattern`.
    pub fn line(&mut self, pattern: &'static str) -> Result<String> {
        let stream = self.app.stderr.as_mut().ok_or("files stderr")?;

        super::wait_re(stream, pattern)
    }

    /// Wait for the first client line `accept` approves.
    pub fn until(&mut self, label: &str, accept: impl Fn(&str) -> bool) -> Result<String> {
        let stream = self.app.stderr.as_mut().ok_or("files stderr")?;

        super::wait_match(stream, label, accept)
    }
}

/// The `width`x`height` rectangle at `x`,`y` as packed RGB bytes.
pub fn crop(frame: &Ppm, x: usize, y: usize, width: usize, height: usize) -> Result<Vec<u8>> {
    if x + width > frame.width || y + height > frame.height {
        return Err(format!("crop {x},{y} {width}x{height} outside the frame"));
    }

    let mut out = Vec::with_capacity(width * height * 3);

    for row in y..y + height {
        let at = (row * frame.width + x) * 3;
        out.extend_from_slice(&frame.data[at..at + width * 3]);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_takes_the_rectangle() {
        let mut bytes = b"P6\n3 2\n255\n".to_vec();
        bytes.extend((1..=6).flat_map(|value| [value; 3]));
        let frame = Ppm::parse(&bytes).expect("ppm");

        assert_eq!(crop(&frame, 1, 1, 2, 1).expect("crop"), [5, 5, 5, 6, 6, 6]);
        assert!(crop(&frame, 2, 0, 2, 1).is_err());
    }
}
