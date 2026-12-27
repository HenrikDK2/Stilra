//! Cached window icon sources and background AppImage extraction.

use crate::{Desktop, Icons, PixelIcon, load};
use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};
use stilra_icons_pixels::straight_argb;

use stilra_sys::{file_map::FileStamp, fs::open_regular};
use stilra_sys_dmabuf::pool::Background;

const APP_IMAGE_CACHE: usize = 32;
const APP_IMAGE_SIDE: u32 = 96;
const LIMIT: u64 = 1 << 20;

enum Job {
    Process(u32, Desktop),
    AppImage(PathBuf, FileStamp, File, Desktop),
}

enum Artwork {
    Process(u32, ProcessArtwork),
    AppImage(PathBuf, FileStamp, Option<Vec<u32>>),
}

#[derive(Default)]
pub(super) struct ProcessArtwork {
    pub icon: Option<Vec<u8>>,
    image: Option<PathBuf>,
}

pub(super) enum AppImageIcon {
    Pending(FileStamp),
    Ready(FileStamp, Option<PixelIcon>),
}

/// Artwork advertised by a running app and its process fallback.
///
/// ```text
/// let source = stilra_icons_themes::WindowIcon { pid: 42, ..Default::default() };
/// assert!(source.pixels.is_none());
/// ```
#[derive(Clone, Default, PartialEq)]
pub struct WindowIcon {
    pub pid: u32,
    pub name: String,
    pub pixels: Option<PixelIcon>,
}

/// Extracts running AppImage artwork off the event loop. Watch its descriptor
/// and apply results to the icon cache when it becomes readable.
///
/// ```no_run
/// let worker = stilra_icons_themes::ProcessIcons::new(stilra_icons_themes::Desktop::NONE)?;
/// let mut icons = stilra_icons_themes::Icons::default();
/// icons.update_windows(Default::default(), &worker, |_| {});
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ProcessIcons(Background<Artwork, Job>, Desktop);

impl ProcessIcons {
    pub fn new(desktop: Desktop) -> io::Result<Self> {
        Background::with_jobs("appimage-icons", |job| match job {
            Job::Process(pid, desktop) => Artwork::Process(pid, extract(pid, desktop)),
            Job::AppImage(path, stamp, file, desktop) => {
                let pixels = app_image_pixels(&file, desktop);
                Artwork::AppImage(path, stamp, pixels)
            }
        })
        .map(|worker| Self(worker, desktop))
    }

    pub fn complete(&self, icons: &mut Icons, mut changed: impl FnMut(&str)) {
        let mut results = Vec::new();
        self.0.finished(&mut results);

        for result in results {
            let (pid, artwork) = match result {
                Artwork::Process(pid, artwork) => (pid, artwork),
                Artwork::AppImage(path, stamp, pixels) => {
                    icons.finish_image(&path, stamp, pixels);
                    continue;
                }
            };

            let Some(process) = icons.processes.get_mut(&pid) else {
                continue;
            };

            *process = artwork;

            if process.icon.is_none() && process.image.is_none() {
                continue;
            }

            for (id, _) in icons.windows.iter().filter(|(_, source)| source.pid == pid) {
                icons.cache.remove(id);

                if icons
                    .loading
                    .as_ref()
                    .is_some_and(|(key, _)| key.app_id == *id)
                {
                    icons
                        .requests
                        .push_front(icons.loading.take().expect("checked above").0);
                }

                changed(id);
            }
        }
    }
}

impl AsFd for ProcessIcons {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Icons {
    /// AppImage executable path from cached process metadata.
    /// ```text
    /// let icons = stilra_icons_themes::Icons::default();
    /// assert!(icons.process_app_image(42).is_none());
    /// ```
    pub fn process_app_image(&self, pid: u32) -> Option<&Path> {
        self.processes.get(&pid)?.image.as_deref()
    }

    /// Queue artwork for a launch, sharing results and misses by executable path.
    pub fn request_app_image(&mut self, path: &Path, worker: &ProcessIcons) {
        let Some((stamp, file)) = self.begin_image(path) else {
            return;
        };

        worker
            .0
            .submit(Job::AppImage(path.to_owned(), stamp, file, worker.1));
    }

    fn begin_image(&mut self, path: &Path) -> Option<(FileStamp, File)> {
        let Some((file, stamp)) = open_regular(path).ok().and_then(|f| {
            let stamp = FileStamp::of(&f).ok()?;
            Some((f, stamp))
        }) else {
            self.app_images.retain(|(key, _)| key != path);
            return None;
        };

        if let Some((_, entry)) = self.app_images.iter_mut().find(|(key, _)| key == path) {
            let (AppImageIcon::Pending(previous) | AppImageIcon::Ready(previous, _)) = entry;
            if *previous == stamp {
                return None;
            }

            *entry = AppImageIcon::Pending(stamp);
            return Some((stamp, file));
        }

        if self.app_images.len() == APP_IMAGE_CACHE {
            let index = self
                .app_images
                .iter()
                .position(|(_, icon)| matches!(icon, AppImageIcon::Ready(..)))?;

            self.app_images.remove(index);
        }

        self.app_images
            .push_back((path.to_owned(), AppImageIcon::Pending(stamp)));
        Some((stamp, file))
    }

    fn finish_image(&mut self, path: &Path, stamp: FileStamp, pixels: Option<Vec<u32>>) {
        let Some((_, entry)) = self.app_images.iter_mut().find(|(key, _)| key == path) else {
            return;
        };
        if !matches!(entry,AppImageIcon::Pending(current) if *current==stamp) {
            return;
        }

        if open_regular(path)
            .and_then(|file| FileStamp::of(&file))
            .ok()
            != Some(stamp)
        {
            self.app_images.retain(|(key, _)| key != path);
            return;
        }
        let side = APP_IMAGE_SIDE as usize;
        *entry = AppImageIcon::Ready(stamp, pixels.and_then(|p| PixelIcon::argb(side, side, p)));
    }

    /// Return the embedded artwork once the worker has loaded it.
    pub fn app_image(&self, path: &Path) -> Option<&PixelIcon> {
        self.app_images.iter().find_map(|(key, icon)| match icon {
            AppImageIcon::Ready(_, Some(icon)) if key == path => Some(icon),
            _ => None,
        })
    }

    /// Replace the running app sources, keeping unaffected rasters and cached process misses.
    pub fn update_windows(
        &mut self,
        windows: HashMap<String, WindowIcon>,
        worker: &ProcessIcons,
        mut changed: impl FnMut(&str),
    ) {
        for id in self
            .windows
            .keys()
            .chain(windows.keys().filter(|id| !self.windows.contains_key(*id)))
        {
            if self.windows.get(id) != windows.get(id) {
                self.cache.remove(id);

                if self
                    .loading
                    .as_ref()
                    .is_some_and(|(key, _)| key.app_id == *id)
                {
                    self.requests
                        .push_front(self.loading.take().expect("checked above").0);
                }

                changed(id);
            }
        }

        self.processes
            .retain(|pid, _| windows.values().any(|source| source.pid == *pid));

        for source in windows.values() {
            if source.pid != 0
                && let std::collections::hash_map::Entry::Vacant(slot) =
                    self.processes.entry(source.pid)
            {
                slot.insert(ProcessArtwork::default());
                worker.0.submit(Job::Process(source.pid, worker.1));
            }
        }

        self.windows = windows;
    }
}

fn app_image_pixels(file: &File, desktop: Desktop) -> Option<Vec<u32>> {
    let bytes = (desktop.app_image_icon)(file, LIMIT)?;
    let mut raster = load::decode(&bytes, APP_IMAGE_SIDE)?;
    raster
        .pixels
        .iter_mut()
        .for_each(|pixel| *pixel = straight_argb(*pixel));

    Some(raster.pixels)
}

fn extract(pid: u32, desktop: Desktop) -> ProcessArtwork {
    let process = format!("/proc/{pid}");
    let exe = format!("{process}/exe");
    let image = std::fs::read_link(&exe)
        .ok()
        .filter(|path| path.is_absolute() && (desktop.is_app_image)(path));
    if let Some(icon) = File::open(&exe)
        .ok()
        .and_then(|file| (desktop.app_image_icon)(&file, LIMIT))
    {
        return ProcessArtwork {
            icon: Some(icon),
            image,
        };
    }

    let mut artwork = image_from_env(&process, desktop).unwrap_or_default();
    artwork.image = artwork.image.or(image);

    artwork
}

fn image_from_env(process: &str, desktop: Desktop) -> Option<ProcessArtwork> {
    let mut env = Vec::new();
    File::open(format!("{process}/environ"))
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut env)
        .ok()?;

    if env.len() as u64 > LIMIT {
        return None;
    }

    let path = env
        .split(|byte| *byte == 0)
        .find_map(|value| value.strip_prefix(b"APPIMAGE="))?;
    let path = Path::new(OsStr::from_bytes(path));

    if !path.is_absolute() {
        return None;
    }

    let icon = (desktop.app_image_icon)(&open_regular(path).ok()?, LIMIT);
    let image = (desktop.is_app_image)(path).then(|| path.to_owned());

    Some(ProcessArtwork { icon, image })
}

#[test]
fn app_image_replacement_invalidates_misses_and_late_results() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".app-image-").unwrap();
    let path = dir.path().join("demo.AppImage");
    let mut icons = Icons::default();
    let pixels = |c| Some(vec![c; (APP_IMAGE_SIDE * APP_IMAGE_SIDE) as usize]);
    std::fs::write(&path, "a").unwrap();
    let (miss, _) = icons.begin_image(&path).unwrap();
    icons.finish_image(&path, miss, None);
    assert!(icons.begin_image(&path).is_none());

    std::fs::write(&path, "ab").unwrap();
    let (old, _) = icons.begin_image(&path).unwrap();
    let staged = path.with_extension("new");
    std::fs::write(&staged, "cd").unwrap();
    std::fs::rename(staged, &path).unwrap();

    let (new, _) = icons.begin_image(&path).unwrap();
    icons.finish_image(&path, old, pixels(0xffff0000));
    assert!(icons.app_image(&path).is_none());
    icons.finish_image(&path, new, pixels(0xff00ff00));
    icons
        .app_image(&path)
        .unwrap()
        .with_raster(1, |p| assert_eq!(p, [0xff00ff00]));
    std::fs::write(&path, "third").unwrap();
    assert!(icons.begin_image(&path).is_some());
    assert!(icons.app_image(&path).is_none());
}
