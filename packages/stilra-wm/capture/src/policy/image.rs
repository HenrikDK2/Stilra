//! Direct grants bind a rule or saved answer to one on-disk executable.
//! Recheck the connecting process on each new privileged operation. A Wayland
//! socket may still be shared, so this is not per-message authentication.

use std::{
    fs,
    os::unix::{fs::MetadataExt, net::UnixStream},
    path::{Path, PathBuf},
};
use stilra_sys::peercred::PeerProcess;

/// One executable file as it was on disk: a replaced or changed file is another image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub path: String,
    device: u64,
    inode: u64,
    seconds: i64,
    nanos: i64,
}

impl Image {
    fn read(path: String, source: &Path) -> Option<Self> {
        let metadata = source.metadata().ok()?;
        (metadata.is_file() && metadata.mode() & 0o111 != 0).then(|| Self {
            path,
            device: metadata.dev(),
            inode: metadata.ino(),
            seconds: metadata.ctime(),
            nanos: metadata.ctime_nsec(),
        })
    }

    fn from_path(path: &Path) -> Option<Self> {
        let real = path.canonicalize().ok()?;
        Self::read(real.to_str()?.into(), &real)
    }

    fn running(pid: u32) -> Option<Self> {
        let proc = PathBuf::from(format!("/proc/{pid}/exe"));
        let path = fs::read_link(&proc).ok()?;
        let image = Self::read(path.to_str()?.into(), &proc)?;
        // A replaced or deleted program must not authorize its successor.
        (Some(&image) == Self::from_path(&path).as_ref()).then_some(image)
    }

    /// The line that stores this image; [`Image::parse`] reads it.
    pub fn record(&self) -> String {
        format!(
            "v2\t{}\t{}\t{}\t{}\t{}",
            self.device, self.inode, self.seconds, self.nanos, self.path
        )
    }

    /// Reads a [`Image::record`] line; `None` for every other text.
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.strip_prefix("v2\t")?.splitn(5, '\t');
        let device = fields.next()?.parse().ok()?;
        let inode = fields.next()?.parse().ok()?;
        let seconds = fields.next()?.parse().ok()?;
        let nanos = fields.next()?.parse().ok()?;
        let path = fields.next()?;
        super::saved::recordable(path).then(|| Self {
            device,
            inode,
            seconds,
            nanos,
            path: path.into(),
        })
    }
}

/// The process at the other end of a client socket, and the executable it ran when
/// it connected.
pub struct Peer {
    process: PeerProcess,
    pid: u32,
    image: Image,
}

impl Peer {
    /// The peer of `socket`; `None` unless process `pid` still runs `exe` unchanged.
    pub fn new(socket: &UnixStream, pid: u32, exe: &str) -> Option<Self> {
        let process = PeerProcess::from_socket(socket).ok()?;
        let image = Image::running(pid)?;
        (image.path == exe && process.is_alive()).then_some(Self {
            process,
            pid,
            image,
        })
    }

    /// The executable while the process lives and still runs it unchanged.
    pub fn current(&self) -> Option<&Image> {
        (Image::running(self.pid).as_ref() == Some(&self.image) && self.process.is_alive())
            .then_some(&self.image)
    }
}

/// A basename may abbreviate exactly one trusted installation. An explicit
/// absolute path also supports user-selected local builds.
pub fn resolve(pattern: &str) -> Option<Image> {
    let path = Path::new(pattern);
    if path.is_absolute() {
        return Image::from_path(path);
    }
    if pattern.is_empty() || pattern.contains('/') {
        return None;
    }
    let mut resolved = None;
    for directory in std::env::split_paths(&std::env::var_os("PATH")?) {
        let candidate = directory.join(pattern);
        if !candidate.is_file() {
            continue;
        }
        if !candidate.is_absolute() {
            return None;
        }

        let verified = stilra_os_files::permissions::verified_tool(&candidate).ok()?;
        let image = Image::from_path(&verified)?;
        if resolved.as_ref().is_some_and(|previous| previous != &image) {
            return None;
        }
        resolved = Some(image);
    }
    resolved
}

/// Restrictive rules also match what /proc reports after following an alias.
/// A basename without a unique trusted resolution still matches literally.
pub fn alias(pattern: &str) -> Option<String> {
    let path = Path::new(pattern);
    if path.is_absolute() {
        path.canonicalize()
            .ok()?
            .into_os_string()
            .into_string()
            .ok()
    } else {
        resolve(pattern).map(|image| image.path)
    }
}
