//! Prepare, write and verify disk images using caller-owned descriptors.

use std::{
    fs::{File, Metadata},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd},
        unix::fs::{FileExt, MetadataExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use stilra_sys::{event::Poll, eventfd::EventFd, fs};

const CHUNK: usize = 1024 * 1024;
const UPDATE: Duration = Duration::from_millis(100);

/// A cancellation flag with a readable descriptor for interruptible preparation.
/// ```text
/// let stop = stilra_disk_image::Cancel::new()?;
/// stop.request();
/// assert!(stop.check().is_err());
/// ```
#[derive(Clone)]
pub struct Cancel(Arc<(AtomicBool, EventFd)>);

impl Cancel {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Arc::new((
            AtomicBool::new(false),
            EventFd::new(0, false)?,
        ))))
    }

    pub fn request(&self) {
        if !self.0.0.swap(true, Ordering::AcqRel) {
            let _ = self.0.1.signal(1);
        }
    }

    pub fn check(&self) -> io::Result<()> {
        if self.0.0.load(Ordering::Acquire) {
            Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled"))
        } else {
            Ok(())
        }
    }
}

impl AsFd for Cancel {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.1.as_fd()
    }
}

/// Byte count and elapsed time for one pass.
/// ```
/// use stilra_disk_image::Progress;
/// let fraction = |p: Progress| p.bytes as f64 / p.total as f64;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub verifying: bool,
    pub bytes: u64,
    pub total: u64,
    pub elapsed: Duration,
}

/// An open image with known expanded length.
/// ```no_run
/// use stilra_disk_image::{Image, Cancel};
/// let image = Image::open("disk.iso".as_ref(), &Cancel::new()?)?;
/// println!("{}", image.size());
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Image {
    file: File,
    stamp: SourceStamp,
    source_device: u64,
}

#[derive(PartialEq, Eq)]
struct SourceStamp {
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<Metadata> for SourceStamp {
    fn from(metadata: Metadata) -> Self {
        Self {
            size: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

fn xz() -> Option<PathBuf> {
    fs::find_executable("xz", std::env::split_paths(&std::env::var_os("PATH")?))
}

static XZ: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Cache optional decoder availability before entering an input loop.
pub fn discover_decoder() {
    XZ.get_or_init(xz);
}

pub fn supported(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    name.ends_with(".iso")
        || name.ends_with(".img")
        || name.ends_with(".img.xz") && XZ.get_or_init(xz).is_some()
}

impl Image {
    pub fn open(path: &Path, cancel: &Cancel) -> io::Result<Self> {
        cancel.check()?;
        let source = fs::open_regular(path)?;
        let source_device = source.metadata()?.dev();
        let compressed = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xz"));
        let file = if compressed {
            expand(source, cancel, MAX_EXPANDED)?
        } else {
            source
        };
        Self::from_file(file, source_device)
    }

    fn from_file(file: File, source_device: u64) -> io::Result<Self> {
        let stamp = SourceStamp::from(file.metadata()?);
        if stamp.size == 0 {
            return Err(io::Error::other("The image is empty"));
        }

        Ok(Self {
            file,
            stamp,
            source_device,
        })
    }

    pub fn size(&self) -> u64 {
        self.stamp.size
    }

    pub fn source_device(&self) -> u64 {
        self.source_device
    }

    fn check_source(&self) -> io::Result<()> {
        if SourceStamp::from(self.file.metadata()?) != self.stamp {
            return Err(io::Error::other(
                "The source image changed after it was opened",
            ));
        }
        Ok(())
    }

    /// Copy and verify exactly the image length using positional I/O.
    /// The caller holds exclusive access and has checked the target's size.
    pub fn write_and_verify(
        &self,
        target: File,
        cancel: &Cancel,
        mut report: impl FnMut(Progress),
    ) -> io::Result<()> {
        cancel.check()?;
        self.check_source()?;
        let mut source = vec![0; CHUNK];
        let mut readback = vec![0; CHUNK];
        let total = self.size();

        for verifying in [false, true] {
            let start = Instant::now();
            let mut last = start;
            let mut bytes = 0;
            report(Progress {
                verifying,
                bytes,
                total,
                elapsed: Duration::ZERO,
            });

            while bytes < total {
                cancel.check()?;
                let count = (total - bytes).min(CHUNK as u64) as usize;
                let chunk = &mut source[..count];
                self.file.read_exact_at(chunk, bytes)?;
                cancel.check()?;

                if verifying {
                    target.read_exact_at(&mut readback[..count], bytes)?;

                    verify(chunk, &readback[..count], bytes)?;
                } else {
                    target.write_all_at(chunk, bytes)?;
                }

                bytes += count as u64;
                let now = Instant::now();

                if bytes == count as u64 || bytes == total || now.duration_since(last) >= UPDATE {
                    report(Progress {
                        verifying,
                        bytes,
                        total,
                        elapsed: now.duration_since(start),
                    });
                    last = now;
                }
            }

            if !verifying {
                target.sync_all()?;
                fs::discard_file_cache(&target)?;
            }

            self.check_source()?;
        }

        cancel.check()
    }
}

/// Largest expanded `.img.xz` kept in the temporary file.
const MAX_EXPANDED: u64 = 16 << 30;
/// Headroom reserved on the scratch filesystem so expansion cannot fill it to 100%.
const SCRATCH_HEADROOM: u64 = 256 << 20;

fn scratch_limit(limit: u64, available: u64) -> u64 {
    let reserve = SCRATCH_HEADROOM.min(available / 4);
    limit.min(available.saturating_sub(reserve))
}

fn open_scratch(limit: u64) -> io::Result<(File, u64)> {
    let mut candidates = Vec::with_capacity(3);
    if let Some(dir) = std::env::var_os("TMPDIR").filter(|value| !value.is_empty()) {
        candidates.push(PathBuf::from(dir));
    }
    // Prefer disk-backed `/var/tmp` over RAM-backed `/tmp` `tmpfs` for multi-GiB images.
    candidates.push(PathBuf::from("/var/tmp"));
    let temp = std::env::temp_dir();
    if !candidates.contains(&temp) {
        candidates.push(temp);
    }

    choose_scratch(
        limit,
        candidates.into_iter().map(|directory| {
            let file = fs::scratch_file(&directory)?;
            let descriptor = PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
            let available = fs::statvfs(&descriptor)?.available;
            Ok((file, available))
        }),
    )
}

fn choose_scratch<T>(
    limit: u64,
    candidates: impl IntoIterator<Item = io::Result<(T, u64)>>,
) -> io::Result<(T, u64)> {
    let mut best = None;
    let mut error = io::Error::other("No scratch directory has space for the image");
    for candidate in candidates {
        let (file, available) = match candidate {
            Ok(candidate) => candidate,
            Err(failure) => {
                error = failure;
                continue;
            }
        };

        let effective = scratch_limit(limit, available);
        if effective == 0 {
            continue;
        }
        if effective == limit {
            return Ok((file, effective));
        }
        if best.as_ref().is_none_or(|&(_, space)| effective > space) {
            best = Some((file, effective));
        }
    }

    best.ok_or(error)
}

fn expand(source: File, cancel: &Cancel, limit: u64) -> io::Result<File> {
    let program = XZ
        .get_or_init(xz)
        .as_ref()
        .ok_or_else(|| io::Error::other("Install xz to open compressed disk images"))?;
    let (mut expanded, limit) = open_scratch(limit)?;
    let poll = Poll::new()?;
    poll.watch(cancel.0.1.as_fd(), 0)?;
    let mut command = Command::new(program);
    stilra_sys::event::restore_signals_in_child(&mut command);
    let mut child = command
        .args(["--decompress", "--stdout", "--"])
        .env_remove("XZ_OPT")
        .env_remove("XZ_DEFAULTS")
        .stdin(source)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdout.take().expect("stdout is piped");
    let result: io::Result<()> = (|| {
        poll.watch(pipe.as_fd(), 1)?;
        let mut buffer = vec![0; CHUNK];
        let mut written = 0u64;

        loop {
            poll.wait()?;
            cancel.check()?;
            let count = pipe.read(&mut buffer)?;

            if count == 0 {
                return Ok(());
            }

            written += count as u64;

            if written > limit {
                return Err(io::Error::other("The compressed image expands too far"));
            }

            expanded.write_all(&buffer[..count])?;
        }
    })();

    if result.is_err() {
        let _ = child.kill();
    }

    let status = child.wait();
    result?;

    if !status?.success() {
        return Err(io::Error::other("Could not decompress the image"));
    }

    Ok(expanded)
}

fn verify(chunk: &[u8], readback: &[u8], offset: u64) -> io::Result<()> {
    if chunk != readback {
        let within = chunk
            .iter()
            .zip(readback)
            .position(|(a, b)| a != b)
            .unwrap_or(chunk.len().min(readback.len()));
        return Err(io::Error::other(format!(
            "Verification mismatch at byte {}",
            offset + within as u64
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
