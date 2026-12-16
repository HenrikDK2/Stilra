use std::{
    fs,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use stilra_image::{Image, ImageMetadata, Preview};
use stilra_os::mountinfo;
use stilra_sys::fs::{open_regular, statvfs};

use super::{Checksum, Storage};

const HEADER_LIMIT: usize = 256 * 1024;
const PREVIEW_LIMIT: u64 = 16 * 1024 * 1024;

/// Runs `command` to completion, killing it as soon as `stop` is set.
fn output_until(mut command: Command, stop: &AtomicBool) -> io::Result<Output> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdout.take().expect("piped stdout");
    let reader = std::thread::spawn(move || {
        let mut stdout = Vec::new();
        let _ = pipe.read_to_end(&mut stdout);
        stdout
    });

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();

                return Err(error);
            }
        }

        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();

            return Err(io::Error::new(io::ErrorKind::Interrupted, "Stopped"));
        }

        std::thread::sleep(Duration::from_millis(20));
    };

    Ok(Output {
        status,
        stdout: reader.join().unwrap_or_default(),
        stderr: Vec::new(),
    })
}

pub(super) fn read(path: &Path, mime: &str, stop: &AtomicBool) -> (Vec<String>, Option<Image>) {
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
            details = media(file, stop, || Command::new("ffprobe"));
        }
    }

    (details, preview)
}

fn media(mut file: fs::File, stop: &AtomicBool, probe: impl Fn() -> Command) -> Vec<String> {
    let run = |input: fs::File, protocol: &str, url: &str| {
        let mut command = probe();
        command
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                protocol,
                "-probesize",
                "262144",
                "-analyzeduration",
                "500000",
                "-show_entries",
                "format=duration,bit_rate:stream=codec_name,codec_type,width,height",
                "-of",
                "compact=p=1:nk=0",
                "-i",
                url,
            ])
            .stdin(input);

        output_until(command, stop)
    };

    // fd: keeps stdin seekable for duration and bitrate. Older ffprobe
    // versions reject the protocol before reading the shared file offset.
    let first = file.try_clone().and_then(|input| run(input, "fd", "fd:"));
    let result = first.and_then(|result| {
        if !result.status.success()
            && result.stdout.is_empty()
            && !stop.load(Ordering::Relaxed)
            && file.stream_position()? == 0
        {
            run(file, "pipe", "pipe:0")
        } else {
            Ok(result)
        }
    });
    let Ok(result) = result else {
        return Vec::new();
    };

    let output = String::from_utf8_lossy(&result.stdout);
    let mut details = Vec::new();

    for line in output.lines() {
        let fields = line
            .split('|')
            .skip(1)
            .filter_map(|field| field.split_once('='));
        let field = |key| {
            fields.clone().find_map(|(name, value)| {
                (name == key && !value.is_empty() && value != "N/A").then_some(value)
            })
        };

        if let Some(duration) = field("duration") {
            details.push(format!("Duration  {duration} s"));
        }

        if let (Some(width), Some(height)) = (field("width"), field("height"))
            && width != "0"
            && height != "0"
        {
            details.push(format!("Resolution  {width} × {height}"));
        }

        if let Some(codec) = field("codec_name") {
            let label = match field("codec_type") {
                Some("video") => "Video codec",
                Some("audio") => "Audio codec",
                Some("subtitle") => "Subtitle codec",
                _ => "Codec",
            };

            details.push(format!("{label}  {codec}"));
        }

        if let Some(rate) = field("bit_rate") {
            details.push(format!("Bitrate  {rate} bit/s"));
        }
    }

    details
}

pub(super) fn checksum(path: &Path, algorithm: Checksum, stop: &AtomicBool) -> io::Result<String> {
    let command = match algorithm {
        Checksum::Sha256 => "sha256sum",
        Checksum::Md5 => "md5sum",
    };

    let mut process = Command::new(command);
    process.stdin(open_regular(path)?);
    let output = output_until(process, stop)?;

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

pub(super) fn login_uids() -> std::ops::RangeInclusive<u32> {
    let configuration = fs::read_to_string("/etc/login.defs").unwrap_or_default();
    let limit = |name| {
        configuration.lines().find_map(|line| {
            let mut fields = line.split_whitespace();
            (fields.next()? == name)
                .then(|| fields.next()?.parse().ok())
                .flatten()
        })
    };

    limit("UID_MIN").unwrap_or(1000).max(1)..=limit("UID_MAX").unwrap_or(60000)
}

fn account_records(database: &str) -> String {
    let Ok(output) = Command::new("getent").arg(database).output() else {
        return String::new();
    };

    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub(super) fn accounts(database: &str) -> Vec<(u32, String)> {
    account_records(database)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let id = fields.nth(1)?.parse().ok()?;

            Some((id, name.to_owned()))
        })
        .collect()
}

pub(super) fn users() -> (Vec<(u32, String)>, Vec<u32>) {
    let mut users = Vec::new();
    let mut interactive = Vec::new();

    for line in account_records("passwd").lines() {
        let mut fields = line.split(':');
        let Some(name) = fields.next() else { continue };
        let Some(id) = fields.nth(1).and_then(|value| value.parse().ok()) else {
            continue;
        };

        let shell = fields.nth(3).unwrap_or_default();
        let shell = shell.rsplit('/').next().unwrap_or_default();

        if !matches!(shell, "nologin" | "false") {
            interactive.push(id);
        }

        users.push((id, name.to_owned()));
    }

    (users, interactive)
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
            // perf-ok: small bounded `storage`; linear scan beats building an index
            && !storage.iter().any(|entry| entry.mount == mount.point)
        {
            // perf-ok: per-item string, count bounded by the input list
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seekable_media_reports_duration_and_older_probes_keep_codec_details() {
        let path = std::env::temp_dir().join(format!("media-details-{}", std::process::id()));
        fs::write(&path, "sample\n").unwrap();
        let stop = AtomicBool::new(false);
        let read = |version| {
            media(fs::File::open(&path).unwrap(), &stop, || {
                let mut probe = Command::new("sh");
                // Model a format whose duration needs a seek to the end.
                probe.args([
                    "-c",
                    r#"
                    for input; do :; done
                    if [ "$input" = fd: ] && [ "$0" = old ]; then exit 1; fi
                    read -r sample
                    [ "$sample" = sample ] || exit 1
                    echo 'stream|codec_name=opus|codec_type=audio'
                    if [ "$input" = fd: ]; then echo 'format|duration=2'; fi
                "#,
                    version,
                ]);

                probe
            })
        };

        let current = read("current");
        let older = read("old");
        fs::remove_file(path).unwrap();
        assert_eq!(current, ["Audio codec  opus", "Duration  2 s"]);
        assert_eq!(older, ["Audio codec  opus"]);
    }
}
