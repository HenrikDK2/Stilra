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
        self.source = mountinfo::read_snapshot(|| {
            file.seek(SeekFrom::Start(0))?;
            let mut source = std::mem::take(&mut self.source);
            source.clear();
            file.read_to_end(&mut source)?;
            Ok(source)
        })?;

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

    pub fn shared_device(&self, paths: &[PathBuf]) -> Option<Device> {
        let (first, rest) = paths.split_first()?;
        let device = self.device(first)?;
        rest.iter()
            .all(|path| self.device(path) == Some(device))
            .then_some(device)
    }

    pub fn device(&self, path: &Path) -> Option<Device> {
        self.points
            .iter()
            .find(|(point, _)| path.starts_with(point))
            .map(|(_, device)| *device)
    }
}

#[test]
fn drag_device_comes_from_the_selected_paths_including_nested_mounts() {
    let mounts = Mounts {
        points: vec![("/root/usb".into(), [8, 2]), ("/root".into(), [8, 1])],
        ..Mounts::default()
    };
    let usb = PathBuf::from("/root/usb/deep/duplicate.txt");
    let other_usb = PathBuf::from("/root/usb/duplicate.txt");
    let local = PathBuf::from("/root/local/duplicate.txt");
    assert_eq!(
        mounts.shared_device(&[usb.clone(), other_usb]),
        Some([8, 2])
    );
    assert_eq!(mounts.shared_device(&[usb, local]), None);
}
