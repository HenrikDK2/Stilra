mod watch;

use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::Arc,
};

use stilra_image::ImageMetadata;
use stilra_os::mountinfo;
pub use watch::{PropertyLease, PropertyWatch};

pub struct Properties {
    pub bytes: u64,
    pub files: u64,
    pub folders: u64,
    pub incomplete: bool,
    pub modified: i64,
    pub mode: u32,
    pub details: Vec<String>,
    pub lease: Option<PropertyLease>,
}

impl Properties {
    pub fn read(path: &Path, watch: Option<Arc<PropertyWatch>>) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        let mut properties = Self {
            bytes: metadata.len(),
            files: 0,
            folders: 0,
            incomplete: false,
            modified: metadata.mtime(),
            mode: metadata.mode(),
            details: Vec::new(),
            lease: watch.map(PropertyLease::new),
        };

        if metadata.is_dir() {
            properties.bytes = 0;
            properties.sum(path);
        } else if metadata.is_file() {
            properties.image(path);
        }

        if let Ok(source) = fs::read("/proc/self/mountinfo") {
            let mount = mountinfo::parse(&source)
                .filter(|mount| path.starts_with(&mount.point))
                .max_by_key(|mount| mount.point.as_os_str().len());

            if let Some(mount) = mount {
                properties
                    .details
                    .push(format!("Filesystem  {}", mount.filesystem));
                properties
                    .details
                    .push(format!("Mount  {}", mount.point.display()));
                let id = format!("{}:{}", mount.device[0], mount.device[1]);

                if let Some(model) = drive_model(&id) {
                    properties.details.push(format!("Drive  {model}"));
                }
            }
        }

        Ok(properties)
    }

    fn sum(&mut self, root: &Path) {
        let mut pending = vec![root.to_owned()];

        while let Some(path) = pending.pop() {
            if let Some(lease) = &mut self.lease {
                lease.add(&path);
            }

            let Ok(entries) = fs::read_dir(path) else {
                self.incomplete = true;
                continue;
            };

            for entry in entries {
                let Ok(entry) = entry else {
                    self.incomplete = true;
                    continue;
                };

                let Ok(metadata) = entry.metadata() else {
                    self.incomplete = true;
                    continue;
                };

                if metadata.is_dir() {
                    self.folders += 1;
                    pending.push(entry.path());
                } else {
                    self.files += 1;
                    self.bytes = self.bytes.saturating_add(metadata.len());
                }
            }
        }
    }

    fn image(&mut self, path: &Path) {
        let mut header = Vec::new();

        if File::open(path)
            .and_then(|file| file.take(256 * 1024).read_to_end(&mut header))
            .is_ok()
            && let Some(image) = ImageMetadata::read(&header)
        {
            self.details
                .push(format!("Image  {} × {}", image.width, image.height));

            if let Some(exif) = image.exif {
                self.details
                    .extend(exif.date_time_original.map(|date| format!("Taken  {date}")));
                self.details
                    .extend(exif.model.map(|camera| format!("Camera  {camera}")));
            }
        }
    }
}

fn drive_model(id: &str) -> Option<String> {
    let block = fs::canonicalize(Path::new("/sys/dev/block").join(id)).ok()?;

    let disk = if block.join("partition").exists() {
        block.parent()?
    } else {
        &block
    };
    let model = fs::read_to_string(disk.join("device/model")).ok()?;

    Some(model.trim().to_owned())
}
