use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use files_ops::lanes::Device;
use stilra_os::mountinfo::{self, Mount};

#[derive(Default)]
pub(super) struct Mounts {
    source: Vec<u8>,
    points: Vec<(PathBuf, Device)>,
}

impl Mounts {
    pub fn read(&mut self, file: &mut File) -> io::Result<Vec<Mount>> {
        file.seek(SeekFrom::Start(0))?;
        self.source.clear();
        file.read_to_end(&mut self.source)?;
        let mounts = self.snapshot();
        self.points.clear();
        self.points.extend(
            mounts
                .iter()
                .map(|mount| (mount.point.clone(), mount.device)),
        );
        self.points
            .sort_unstable_by_key(|(point, _)| std::cmp::Reverse(point.as_os_str().len()));

        Ok(mounts)
    }

    pub fn snapshot(&self) -> Vec<Mount> {
        mountinfo::parse(&self.source).collect()
    }

    pub fn device(&self, path: &Path) -> Option<Device> {
        self.points
            .iter()
            .find(|(point, _)| path.starts_with(point))
            .map(|(_, device)| *device)
    }
}
