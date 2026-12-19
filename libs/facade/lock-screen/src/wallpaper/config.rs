//! The account's configured wallpaper: path, placement mode and color, as the desktop reads them.

use super::Wallpaper;
use std::{
    fs::{self, File},
    io::Read,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
};
use stilra_config::{Alpha, Color};
use stilra_image::{Mode, decode, decode_within, published::DEFAULT_COLOR};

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

pub(super) fn load_confined(home: &Path, uid: u32) -> Option<Wallpaper> {
    let confined = Confined {
        home: home.canonicalize().ok()?,
        uid,
    };

    load(Some(home), Some(&confined))
}

/// The wallpaper block's path, mode and color; later settings win, as on the desktop.
fn settings(source: &str) -> (Option<&str>, Mode, u32) {
    let (mut path, mut mode, mut color) = (None, Mode::Fill, DEFAULT_COLOR);

    for (key, value) in stilra_config::block_settings(source, "wallpaper") {
        match key {
            "path" => path = (!value.is_empty() && value != "@default").then_some(value),
            "mode" => mode = Mode::parse(value).unwrap_or(mode),
            "color" => color = Color::parse(value, Alpha::Never).map_or(color, Color::rgb),
            _ => {}
        }
    }

    (path, mode, color)
}

pub(super) fn load(home: Option<&Path>, confined: Option<&Confined>) -> Option<Wallpaper> {
    let config_home = home.map(|home| home.join(".config"));
    let source = stilra_config::read_user_config(config_home.as_deref(), 1024 * 1024).ok()?;
    let (value, mode, color) = settings(&source);

    let Some(value) = value.filter(|_| mode != Mode::Solid) else {
        return Some(Wallpaper::solid(color));
    };

    let path = if Path::new(value).is_absolute() {
        PathBuf::from(value)
    } else {
        home?.join(value.strip_prefix("~/").unwrap_or(value))
    };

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
            files.iter().find_map(|file| picture(file, Some(confined)))
        } else {
            picture(&real, Some(confined))
        }
    } else if path.is_dir() {
        let files = list_dir_entries(&path, &path)?;
        files.iter().find_map(|file| picture(file, None))
    } else {
        picture(&path, None)
    }?;

    Some(Wallpaper::picture(image, mode, color))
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

fn picture(path: &Path, confined: Option<&Confined>) -> Option<stilra_image::Image> {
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
