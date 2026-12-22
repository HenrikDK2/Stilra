//! Wallpapers of monitors that are plugged in while the session is locked: the desktop draws
//! there too, a moment after the lock screen had to show something.

use std::{io, rc::Rc};
use stilra_image::wallpaper;
use stilra_sys::inotify::DirectoryWatch;

/// Outputs that show the configured picture until the desktop publishes what it shows there.
pub struct Late {
    folders: Rc<DirectoryWatch>,
    waiting: Vec<u32>,
}

impl Late {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            folders: Rc::new(DirectoryWatch::new(&[])?),
            waiting: Vec::new(),
        })
    }

    /// Readable when a picture may have been published.
    pub fn folders(&self) -> Rc<DirectoryWatch> {
        self.folders.clone()
    }

    pub fn wait_for(&mut self, compositor: Option<u32>, output: u32) {
        let folder = compositor.and_then(|pid| wallpaper::folder(pid, output));

        if folder.is_some_and(|folder| self.folders.add(&folder).is_ok())
            && !self.waiting.contains(&output)
        {
            self.waiting.push(output);
        }
    }

    /// Outputs whose picture is there now. They are not waited for any more.
    pub fn arrived(&mut self, compositor: Option<u32>) -> Vec<u32> {
        let published = |output: u32| compositor.and_then(|pid| wallpaper::current(pid, output));

        self.waiting
            .extract_if(.., |output| published(*output).is_some())
            .collect()
    }
}
