//! Prepare, write and verify disk images using caller-owned descriptors.

use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::{FileExt, MetadataExt, PermissionsExt},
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
/// ```
/// let stop = stilra_disk_image::Cancel::new()?;
/// stop.request();
/// assert!(stop.check().is_err());
/// # Ok::<(), std::io::Error>(())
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
    size: u64,
    source_device: u64,
}

fn xz() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join("xz"))
        .find(|path| {
            path.metadata()
                .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
        })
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
            expand(source, cancel)?
        } else {
            source
        };
        let size = file.metadata()?.len();

        if size == 0 {
            return Err(io::Error::other("The image is empty"));
        }

        Ok(Self {
            file,
            size,
            source_device,
        })
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn source_device(&self) -> u64 {
        self.source_device
    }

    /// Copy and verify exactly the image length using positional I/O.
    /// The caller holds exclusive access and has checked the target's size.
    pub fn write_and_verify(
        &self,
        target: File,
        cancel: &Cancel,
        mut report: impl FnMut(Progress),
    ) -> io::Result<()> {
        let mut source = vec![0; CHUNK];
        let mut readback = vec![0; CHUNK];

        for verifying in [false, true] {
            let start = Instant::now();
            let mut last = start;
            let mut bytes = 0;
            report(Progress {
                verifying,
                bytes,
                total: self.size,
                elapsed: Duration::ZERO,
            });

            while bytes < self.size {
                cancel.check()?;
                let count = (self.size - bytes).min(CHUNK as u64) as usize;
                let chunk = &mut source[..count];
                self.file.read_exact_at(chunk, bytes)?;
                cancel.check()?;

                if verifying {
                    target.read_exact_at(&mut readback[..count], bytes)?;

                    if chunk != &readback[..count] {
                        return Err(io::Error::other(format!(
                            "Verification mismatch at byte {bytes}"
                        )));
                    }
                } else {
                    target.write_all_at(chunk, bytes)?;
                }

                bytes += count as u64;
                let now = Instant::now();

                if bytes == count as u64 || bytes == self.size || now.duration_since(last) >= UPDATE
                {
                    report(Progress {
                        verifying,
                        bytes,
                        total: self.size,
                        elapsed: now.duration_since(start),
                    });
                    last = now;
                }
            }

            if !verifying {
                target.sync_all()?;
                fs::discard_file_cache(&target)?;
            }
        }

        cancel.check()
    }
}

fn expand(source: File, cancel: &Cancel) -> io::Result<File> {
    let program = XZ
        .get_or_init(xz)
        .as_ref()
        .ok_or_else(|| io::Error::other("Install xz to open compressed disk images"))?;
    let mut expanded = fs::scratch_file(&std::env::temp_dir())?;
    let poll = Poll::new()?;
    poll.watch(cancel.0.1.as_fd(), 0)?;
    let mut child = Command::new(program)
        .args(["--decompress", "--stdout", "--"])
        .env_remove("XZ_OPT")
        .env_remove("XZ_DEFAULTS")
        .stdin(source)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdout.take().unwrap();
    let result: io::Result<()> = (|| {
        poll.watch(pipe.as_fd(), 1)?;
        let mut buffer = vec![0; CHUNK];

        loop {
            poll.wait()?;
            cancel.check()?;
            let count = pipe.read(&mut buffer)?;

            if count == 0 {
                return Ok(());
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
