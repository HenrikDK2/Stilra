//! The account's configured wallpaper: path, placement mode and color, as the desktop reads them.

use super::{Monitor, Picture, Still, Wallpaper};
use std::{
    fs::{self, File},
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
};
use stilra_config::{Alpha, Color};
use stilra_image_api::Mode;
use stilra_image_decode::{decode, decode_within};
use stilra_image_wallpaper::published::DEFAULT_COLOR;

/// Largest source the greeter decodes for an account that has not signed in yet.
const GREETER_PIXELS: usize = 16 * 1024 * 1024;
/// Maximum directory entries inspected when a wallpaper path points to a directory.
const MAX_WALLPAPER_ENTRIES: usize = 256;

/// Limits for reading as a privileged process: files must be regular, owned by the account and
/// inside its home, and small.
pub(super) struct Confined {
    home: PathBuf,
    uid: u32,
}

pub(super) fn load_confined(
    wallpaper: &mut Wallpaper,
    home: &Path,
    uid: u32,
    monitors: &[Monitor],
) {
    if let Ok(real) = home.canonicalize() {
        load(
            wallpaper,
            Some(home),
            Some(&Confined { home: real, uid }),
            monitors,
        );
    }
}

/// The desktop's wallpaper settings, as the lock and login screens show them.
///
/// ```
/// use std::path::Path;
/// use stilra_lock_screen::wallpaper::Configured;
/// let source = "wallpaper {\n path = ~/beach.png\n}\n";
/// let wallpaper = Configured::parse(source, Some(Path::new("/home/alice")));
/// assert_eq!(wallpaper.path.as_deref(), Some(Path::new("/home/alice/beach.png")));
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct Configured {
    /// The picture or folder, below the account's home unless absolute. None shows the color.
    pub path: Option<PathBuf>,
    pub mode: Mode,
    /// 0xRRGGBB when set, including the desktop color for an explicit reset.
    /// Without a setting, the lock can use its theme background.
    pub color: Option<u32>,
}

impl Configured {
    /// The settings for every monitor. Later ones win, as on the desktop. `wallpaper = off`
    /// shows neither picture nor color.
    pub fn parse(source: &str, home: Option<&Path>) -> Self {
        Self::for_monitor(source, home, "", "")
    }

    /// The settings for the monitor `description` (make, model and serial) on `connector`:
    /// the shared ones, then the blocks that name the connector and the monitor.
    pub fn for_monitor(
        source: &str,
        home: Option<&Path>,
        connector: &str,
        description: &str,
    ) -> Self {
        let mut configured = Self {
            path: None,
            mode: Mode::Fill,
            color: None,
        };

        if switched_off(source) {
            configured.mode = Mode::Solid;
            return configured;
        }

        for block in [None, Some(connector), Some(description)] {
            for (monitor, key, value) in stilra_config::monitor_block_settings(source, "wallpaper")
            {
                if monitor == block {
                    configured.apply(home, key, value);
                }
            }
        }

        if configured.mode == Mode::Solid {
            configured.path = None;
        }

        configured
    }

    fn apply(&mut self, home: Option<&Path>, key: &str, value: &str) {
        match key {
            "path" => {
                self.path = (!value.is_empty() && value != "@default").then(|| below(home, value));
            }
            "mode" if value == "@default" => self.mode = Mode::Fill,
            "mode" => self.mode = Mode::parse(value).unwrap_or(self.mode),
            "color" if value == "@default" => self.color = Some(DEFAULT_COLOR),
            "color" => {
                self.color = Color::parse(value, Alpha::Never)
                    .map(Color::rgb)
                    .or(self.color);
            }
            _ => {}
        }
    }
}

/// Whether the last top-level `wallpaper` switch turns the wallpaper off.
fn switched_off(source: &str) -> bool {
    let mut off = false;

    stilra_config::visit_entries(source, |blocks, entry| {
        if blocks.is_empty()
            && let Some(("wallpaper", value)) = entry.setting()
        {
            off = value == "off";
        }
    });

    off
}

/// `value` with `~` and relative paths resolved against `home`; unchanged without one.
fn below(home: Option<&Path>, value: &str) -> PathBuf {
    let Some(home) = home else {
        return PathBuf::from(value);
    };

    if value == "~" {
        return home.to_owned();
    }

    home.join(value.strip_prefix("~/").unwrap_or(value))
}

/// Adds what the config shows on `monitors` to `wallpaper`, each different setting once. Without
/// monitors, and for those without a setting of their own, that is the one for every monitor.
pub(super) fn load(
    wallpaper: &mut Wallpaper,
    home: Option<&Path>,
    confined: Option<&Confined>,
    monitors: &[Monitor],
) {
    let config_home = home.map(|home| home.join(".config"));
    let Ok(source) = stilra_config::read_user_config(config_home.as_deref(), 1024 * 1024) else {
        return;
    };
    let shared = Configured::parse(&source, home);
    let settings: Vec<_> = monitors
        .iter()
        .map(
            |Monitor {
                 connector,
                 description,
             }| {
                let own = Configured::for_monitor(&source, home, connector, description);
                (connector, own)
            },
        )
        .collect();
    let add = |wallpaper: &mut Wallpaper, setting: &Configured| {
        wallpaper.configured.push(picture(setting, confined)?);
        Some(wallpaper.configured.len() - 1)
    };

    if settings.is_empty() || settings.iter().any(|(_, own)| *own == shared) {
        wallpaper.shared = add(wallpaper, &shared);
    }

    // Settings that have a picture, with its place.
    let mut loaded: Vec<(&Configured, usize)> = Vec::new();

    for (connector, own) in settings.iter().filter(|(_, own)| *own != shared) {
        // perf-ok: one entry for each monitor with its own wallpaper
        let known = loaded.iter().find(|(setting, _)| *setting == own);
        let index = known.map(|&(_, index)| index).or_else(|| {
            let index = add(wallpaper, own)?;
            loaded.push((own, index));
            Some(index)
        });

        if let Some(index) = index {
            wallpaper.own.push(((*connector).clone(), index));
        }
    }
}

fn picture(configured: &Configured, confined: Option<&Confined>) -> Option<Picture> {
    let Configured { path, mode, color } = configured;
    let color = color.unwrap_or(DEFAULT_COLOR);

    let Some(path) = path else {
        return Some(Picture::Solid(color));
    };

    // Without a home, a relative path names no account's file.
    if !path.is_absolute() {
        return None;
    }

    let image = if let Some(confined) = confined {
        let real = path.canonicalize().ok()?;
        if !real.starts_with(&confined.home) {
            return None;
        }
        if real.is_dir() {
            let dir_fd = stilra_sys::fs::open_directory(&real).ok()?;
            if !verify_opened_fd(&dir_fd, confined) {
                return None;
            }
            let files = list_dir_entries(
                Path::new(&format!("/proc/self/fd/{}", dir_fd.as_raw_fd())),
                &real,
            )?;
            files.iter().find_map(|file| decoded(file, Some(confined)))
        } else {
            decoded(&real, Some(confined))
        }
    } else if path.is_dir() {
        let files = list_dir_entries(path, path)?;
        files.iter().find_map(|file| decoded(file, None))
    } else {
        decoded(path, None)
    }?;

    Some(Picture::Placed(Still::new(image), *mode, color))
}

fn list_dir_entries(read_path: &Path, base: &Path) -> Option<Vec<PathBuf>> {
    let mut files: Vec<_> = fs::read_dir(read_path)
        .ok()?
        .take(MAX_WALLPAPER_ENTRIES)
        .flatten()
        .map(|entry| base.join(entry.file_name()))
        .collect();
    files.sort_unstable();
    Some(files)
}

fn verify_opened_fd(file: &File, confined: &Confined) -> bool {
    let Ok(opened) = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())) else {
        return false;
    };
    if !opened.starts_with(&confined.home) {
        return false;
    }

    file.metadata().is_ok_and(|meta| meta.uid() == confined.uid)
}

fn decoded(path: &Path, confined: Option<&Confined>) -> Option<stilra_image_api::Image> {
    match confined {
        None => decode(&super::read(path, 64 * 1024 * 1024)?),
        Some(confined) => decode_within(
            &read_confined(path, confined, 64 * 1024 * 1024)?,
            GREETER_PIXELS,
        ),
    }
    .ok()
}

fn read_confined(path: &Path, confined: &Confined, limit: u64) -> Option<Vec<u8>> {
    let real = path.canonicalize().ok()?;

    if !real.starts_with(&confined.home) {
        return None;
    }

    let file = stilra_sys::fs::open_regular(&real).ok()?;
    if !verify_opened_fd(&file, confined) {
        return None;
    }

    read_file(file, limit)
}

pub(super) fn read_file(file: File, limit: u64) -> Option<Vec<u8>> {
    if file.metadata().ok()?.len() > limit {
        return None;
    }

    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;

    (bytes.len() as u64 <= limit).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn read_confined_and_post_open_fd_guard_reject_escape_outside_home() {
        let base = std::env::temp_dir().join(format!(
            "stilra-wall-confined-{}-{}",
            std::process::id(),
            stilra_sys::time::monotonic_ns()
        ));
        let home = base.join("home");
        let outside = base.join("outside.bin");
        fs::create_dir_all(&home).unwrap();
        fs::write(&outside, b"secret").unwrap();
        let link = home.join("escape");
        symlink(&outside, &link).unwrap();

        let uid = fs::metadata(&home).unwrap().uid();
        let confined = Confined {
            home: home.canonicalize().unwrap(),
            uid,
        };

        assert!(read_confined(&link, &confined, 1024).is_none());
        assert!(read_confined(&outside, &confined, 1024).is_none());

        // Exercise the post-open /proc/self/fd confinement check directly.
        let outside_file = File::open(&outside).unwrap();
        assert!(!verify_opened_fd(&outside_file, &confined));

        let inside = home.join("ok.bin");
        fs::write(&inside, b"ok").unwrap();
        let inside_file = File::open(&inside).unwrap();
        assert!(verify_opened_fd(&inside_file, &confined));
        assert_eq!(
            read_confined(&inside, &confined, 1024).as_deref(),
            Some(&b"ok"[..])
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn list_dir_entries_caps_at_max_wallpaper_entries() {
        let dir = std::env::temp_dir().join(format!(
            "stilra-wall-dir-{}-{}",
            std::process::id(),
            stilra_sys::time::monotonic_ns()
        ));
        fs::create_dir_all(&dir).unwrap();
        for i in 0..(MAX_WALLPAPER_ENTRIES + 12) {
            fs::write(dir.join(format!("img-{i:04}.png")), b"").unwrap();
        }

        let listed = list_dir_entries(&dir, &dir).unwrap();
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(listed.len(), MAX_WALLPAPER_ENTRIES);
    }
}
