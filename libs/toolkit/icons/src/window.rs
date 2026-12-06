//! Cached window icon sources and background AppImage extraction.

use crate::{Icons, PixelIcon};
use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::ffi::OsStrExt,
    },
    path::Path,
};

use stilra_sys::{fs::open_regular, pool::Background};

/// Artwork advertised by a running app and its process fallback.
///
/// ```
/// let source = stilra_icons::WindowIcon { pid: 42, ..Default::default() };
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
/// let worker = stilra_icons::ProcessIcons::new()?;
/// let mut icons = stilra_icons::Icons::default();
/// icons.update_windows(Default::default(), &worker, |_| {});
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ProcessIcons(Background<(u32, Option<Vec<u8>>), u32>);

impl ProcessIcons {
    pub fn new() -> io::Result<Self> {
        Background::with_jobs("appimage-icons", |pid| (pid, extract(pid))).map(Self)
    }

    pub fn complete(&self, icons: &mut Icons, mut changed: impl FnMut(&str)) {
        let mut results = Vec::new();
        self.0.finished(&mut results);

        for (pid, bytes) in results {
            let Some(process) = icons.processes.get_mut(&pid) else {
                continue;
            };

            *process = bytes;

            if process.is_none() {
                continue;
            }

            for (id, _) in icons.windows.iter().filter(|(_, source)| source.pid == pid) {
                icons.cache.remove(id);

                if icons
                    .loading
                    .as_ref()
                    .is_some_and(|(key, _)| key.app_id == *id)
                {
                    icons.requests.push_front(icons.loading.take().unwrap().0);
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
                    self.requests.push_front(self.loading.take().unwrap().0);
                }

                changed(id);
            }
        }

        self.processes
            .retain(|pid, _| windows.values().any(|source| source.pid == *pid));

        for source in windows.values() {
            if source.pid != 0
                && source.pixels.is_none()
                && let std::collections::hash_map::Entry::Vacant(slot) =
                    self.processes.entry(source.pid)
            {
                slot.insert(None);
                worker.0.submit(source.pid);
            }
        }

        self.windows = windows;
    }
}

fn extract(pid: u32) -> Option<Vec<u8>> {
    const LIMIT: u64 = 1 << 20;
    let process = format!("/proc/{pid}");
    let exe = File::open(format!("{process}/exe")).ok();

    if let Some(icon) = exe
        .as_ref()
        .and_then(|file| stilra_desktop::read_app_image_icon(file, LIMIT))
    {
        return Some(icon);
    }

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

    stilra_desktop::read_app_image_icon(&open_regular(path).ok()?, LIMIT)
}
