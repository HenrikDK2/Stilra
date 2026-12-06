use std::{
    fs,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use stilra_image::{Image, ImageMetadata, Preview};
use stilra_os::mountinfo;
use stilra_sys::fs::{open_regular, statvfs};

use super::{Checksum, Storage};

const HEADER_LIMIT: usize = 256 * 1024;
const PREVIEW_LIMIT: u64 = 16 * 1024 * 1024;

pub(super) fn read(path: &Path, mime: &str) -> (Vec<String>, Option<Image>) {
    let mut details = Vec::new();
    let mut preview = None;

    if let Ok(mut file) = open_regular(path) {
        let mut header = Vec::new();

        if (&mut file)
            .take(HEADER_LIMIT as u64)
            .read_to_end(&mut header)
            .is_ok()
            && let Some(image) = ImageMetadata::read(&header)
        {
            details.push(format!("Dimensions  {} × {}", image.width, image.height));

            if let Some(exif) = image.exif {
                details.extend(
                    exif.date_time_original
                        .map(|date| format!("Captured  {date}")),
                );
                details.extend(exif.model.map(|camera| format!("Camera  {camera}")));
            }

            if file
                .metadata()
                .is_ok_and(|metadata| metadata.len() <= PREVIEW_LIMIT)
                && file.take(PREVIEW_LIMIT).read_to_end(&mut header).is_ok()
            {
                preview = Preview::decode(&header, 144)
                    .ok()
                    .map(|preview| preview.image);
            }
        } else if (mime.starts_with("audio/") || mime.starts_with("video/"))
            && file.rewind().is_ok()
        {
            details = media(file);
        }
    }

    (details, preview)
}

fn media(file: fs::File) -> Vec<String> {
    let Ok(result) = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-probesize",
            "262144",
            "-analyzeduration",
            "500000",
            "-show_entries",
            "format=duration:stream=codec_name",
            "-of",
            "default=nw=1",
            "-i",
            "pipe:0",
        ])
        .stdin(file)
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };

    String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter_map(|line| {
            let (field, value) = line.split_once('=')?;

            match field {
                "codec_name" => Some(format!("Codec  {value}")),
                "duration" if value != "N/A" => Some(format!("Duration  {value} s")),
                _ => None,
            }
        })
        .collect()
}

pub(super) fn checksum(path: &Path, algorithm: Checksum) -> io::Result<String> {
    let command = match algorithm {
        Checksum::Sha256 => "sha256sum",
        Checksum::Md5 => "md5sum",
    };

    let output = Command::new(command).stdin(open_regular(path)?).output()?;

    if !output.status.success() {
        return Err(io::Error::other(format!("{command} failed")));
    }

    let result = String::from_utf8_lossy(&output.stdout);

    result
        .split_ascii_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Checksum output unavailable"))
}

pub(super) fn accounts(database: &str) -> Vec<(u32, String)> {
    let Ok(output) = Command::new("getent").arg(database).output() else {
        return Vec::new();
    };

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let id = fields.nth(1)?.parse().ok()?;

            Some((id, name.to_owned()))
        })
        .collect()
}

pub(super) fn storage(paths: &[PathBuf]) -> Vec<Storage> {
    let Ok(source) = fs::read("/proc/self/mountinfo") else {
        return Vec::new();
    };

    let mounts: Vec<_> = mountinfo::parse(&source).collect();
    let mut storage: Vec<Storage> = Vec::new();

    for path in paths {
        let mount = mounts
            .iter()
            .filter(|mount| path.starts_with(&mount.point))
            .max_by_key(|mount| mount.point.as_os_str().len());

        if let Some(mount) = mount
            && !storage.iter().any(|entry| entry.mount == mount.point)
        {
            let id = format!("{}:{}", mount.device[0], mount.device[1]);
            storage.push(Storage {
                filesystem: mount.filesystem.clone(),
                mount: mount.point.clone(),
                device: mount.source.clone(),
                drive: drive_model(&id),
                space: statvfs(&mount.point).ok(),
            });
        }
    }

    storage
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
