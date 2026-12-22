//! Composed wallpaper frames that the session publishes for the login screen.
//!
//! The wallpaper client sends each frame it shows to a trusted service. The service names the
//! account by the socket's peer credentials and stores the frame where only the greeter can
//! read it. The format is raw so the greeter decodes nothing complex: `SWF1`, width and height
//! as little-endian `u32`, then opaque `0xAARRGGBB` pixels, also little-endian.
//!
//! ```no_run
//! use stilra_image::{Image, published};
//! let image = Image { width: 1, height: 1, pixels: vec![0xff1e_1e2e] };
//! published::publish(&published::socket(), "DP-1", &image)?;
//! # Ok::<(), std::io::Error>(())
//! ```

use crate::Image;
use std::{
    fs::{self, DirBuilder},
    io::{self, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};
use stilra_os::{AtomicWrite, xdg};
use stilra_sys::{fs::open_regular, peercred};

mod serve;
pub use serve::{MAX_CLIENTS, Report, serve, sweep};

/// The desktop's background color without a picture, as 0xRRGGBB.
pub const DEFAULT_COLOR: u32 = 0x001e_1e2e;

const MAGIC: [u8; 4] = *b"SWF1";
const HEADER: usize = 12;
/// An 8K output fits with room to spare.
pub const MAX_EDGE: usize = 8192;
pub const MAX_PIXELS: usize = 8192 * 4608;
/// Frames kept per account; a new output name beyond this is refused.
pub const MAX_OUTPUTS: usize = 8;
/// Pixels an account's frames may hold together, bounding the greeter's memory and the disk.
pub const MAX_ACCOUNT_PIXELS: usize = 2 * MAX_PIXELS;
const MAX_NAME: usize = 63;
const SOCKET: &str = "/run/stilra-greeter-backdrop/socket";
/// Each read or write must progress within `STEP`; a whole frame within `DEADLINE`.
const STEP: Duration = Duration::from_secs(2);
const DEADLINE: Duration = Duration::from_secs(10);
const CHUNK: usize = 64 * 1024;

/// The service socket every session publishes to.
pub fn socket() -> PathBuf {
    stilra_sys::test_var!("STILRA_BACKDROP_SOCKET").map_or_else(|| SOCKET.into(), PathBuf::from)
}

/// Where the service stores and the greeter reads frames: both run as the greeter user.
pub fn directory() -> Option<PathBuf> {
    Some(xdg::state_home()?.join("backdrops"))
}

/// Output names become file names: short, plain and never hidden.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("published frame: {what}"),
    )
}

/// Pixel count of a frame of these dimensions, when within the limits.
fn pixels(width: usize, height: usize) -> io::Result<usize> {
    if width == 0 || height == 0 || width.max(height) > MAX_EDGE || width * height > MAX_PIXELS {
        return Err(invalid("dimensions"));
    }

    Ok(width * height)
}

fn header(width: usize, height: usize) -> [u8; HEADER] {
    let mut bytes = [0; HEADER];
    bytes[..4].copy_from_slice(&MAGIC);
    bytes[4..8].copy_from_slice(&(width as u32).to_le_bytes());
    bytes[8..].copy_from_slice(&(height as u32).to_le_bytes());

    bytes
}

fn parse_header(bytes: &[u8; HEADER]) -> io::Result<(usize, usize)> {
    if bytes[..4] != MAGIC {
        return Err(invalid("magic"));
    }

    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let (width, height) = (word(4), word(8));
    pixels(width, height)?;

    Ok((width, height))
}

/// Encode `image` as a published frame, forcing every pixel opaque.
pub fn encode(image: &Image) -> io::Result<Vec<u8>> {
    if pixels(image.width, image.height)? != image.pixels.len() {
        return Err(invalid("pixel count"));
    }

    let mut bytes = Vec::with_capacity(HEADER + image.pixels.len() * 4);
    bytes.extend_from_slice(&header(image.width, image.height));

    for pixel in &image.pixels {
        bytes.extend_from_slice(&(pixel | 0xff00_0000).to_le_bytes());
    }

    Ok(bytes)
}

/// The service takes one frame of an account at a time and refuses a second one.
static PUBLISHING: Mutex<()> = Mutex::new(());

/// Send the frame shown on `output`; returns once the service stored it. Frames of several
/// outputs published at once go one after the other.
pub fn publish(socket: &Path, output: &str, image: &Image) -> io::Result<()> {
    if !valid_name(output) || pixels(image.width, image.height)? != image.pixels.len() {
        return Err(invalid("frame"));
    }

    let _turn = PUBLISHING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut stream = UnixStream::connect(socket)?;
    stream.set_write_timeout(Some(STEP))?;
    stream.set_read_timeout(Some(DEADLINE))?;
    let mut message = vec![output.len() as u8];
    message.extend_from_slice(output.as_bytes());
    message.extend_from_slice(&header(image.width, image.height));
    stream.write_all(&message)?;
    let mut chunk = Vec::with_capacity(CHUNK);

    for pixels in image.pixels.chunks(CHUNK / 4) {
        chunk.clear();
        chunk.extend(
            pixels
                .iter()
                .flat_map(|pixel| (pixel | 0xff00_0000).to_le_bytes()),
        );
        stream.write_all(&chunk)?;
    }

    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = [0];
    stream.read_exact(&mut answer)?;

    (answer == *b"A")
        .then_some(())
        .ok_or_else(|| invalid("refused"))
}

/// Reads that give up once the whole exchange passes its deadline.
struct Bounded<'a> {
    stream: &'a UnixStream,
    /// `stilra_sys::time::monotonic_ns` value after which reads fail.
    deadline: u64,
}

impl Read for Bounded<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if stilra_sys::time::monotonic_ns() >= self.deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "published frame: too slow",
            ));
        }

        self.stream.read(buffer)
    }
}

/// Store one frame from a connected peer as `<directory>/<peer uid>/<output>`, replacing the
/// previous one atomically. The account comes from the peer's credentials, never the message.
pub fn receive(stream: &UnixStream, directory: &Path) -> io::Result<()> {
    store_as(stream, directory, peercred::peer_credentials(stream)?.uid)?;
    accept(stream)
}

/// Tell the peer that its frame is stored.
fn accept(mut stream: &UnixStream) -> io::Result<()> {
    stream.write_all(b"A")
}

/// Store the peer's frame for an account already named by its credentials.
fn store_as(stream: &UnixStream, directory: &Path, uid: u32) -> io::Result<()> {
    stream.set_read_timeout(Some(STEP))?;
    stream.set_write_timeout(Some(STEP))?;
    let mut reader = Bounded {
        stream,
        deadline: stilra_sys::time::monotonic_ns()
            .saturating_add(u64::try_from(DEADLINE.as_nanos()).unwrap_or(u64::MAX)),
    };
    let mut length = [0];
    reader.read_exact(&mut length)?;

    if usize::from(length[0]) > MAX_NAME {
        return Err(invalid("output name"));
    }

    let mut name = vec![0; usize::from(length[0])];
    reader.read_exact(&mut name)?;
    let name = String::from_utf8(name).map_err(|_| invalid("output name"))?;

    if !valid_name(&name) {
        return Err(invalid("output name"));
    }

    let mut head = [0; HEADER];
    reader.read_exact(&mut head)?;
    let (width, height) = parse_header(&head)?;
    let account = account_directory(directory, uid, true)?;
    let target = account.join(&name);

    if fs::symlink_metadata(&target).is_err() && stored(&account)?.len() >= MAX_OUTPUTS {
        return Err(invalid("too many outputs"));
    }

    if pixels_of_others(&account, &name)? + width * height > MAX_ACCOUNT_PIXELS {
        return Err(invalid("account total"));
    }

    AtomicWrite::private(&target)
        .without_sync()
        .write_with(|file| {
            file.write_all(&head)?;
            opaque_chunks(&mut reader, width * height, |chunk| file.write_all(chunk))?;

            match reader.read(&mut [0])? {
                0 => Ok(()),
                _ => Err(invalid("trailing data")),
            }
        })
}

/// Hand `count` pixels to `use_chunk` in byte chunks, refusing any that are not opaque.
fn opaque_chunks(
    reader: &mut impl Read,
    count: usize,
    mut use_chunk: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let mut buffer = vec![0; CHUNK.min(count * 4)];
    let mut left = count * 4;

    while left > 0 {
        let chunk = &mut buffer[..left.min(CHUNK)];
        reader.read_exact(chunk)?;

        if chunk
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0xff)
        {
            return Err(invalid("translucent pixel"));
        }

        use_chunk(chunk)?;
        left -= chunk.len();
    }

    Ok(())
}

/// The account's own directory: a real, private directory owned by this process's user.
fn account_directory(directory: &Path, uid: u32, create: bool) -> io::Result<PathBuf> {
    let account = directory.join(uid.to_string());

    if create {
        match DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&account)
        {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    let meta = fs::symlink_metadata(&account)?;

    if !meta.is_dir() || meta.uid() != peercred::effective_uid() || meta.mode() & 0o077 != 0 {
        return Err(invalid("account directory"));
    }

    Ok(account)
}

/// Output names stored for an account, sorted.
fn stored(account: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<_> = fs::read_dir(account)?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| valid_name(name))
        .collect();
    names.sort_unstable();

    Ok(names)
}

/// Pixels held by the account's frames other than `name`, judged by file size.
fn pixels_of_others(account: &Path, name: &str) -> io::Result<usize> {
    let mut total = 0usize;

    for other in stored(account)?.iter().filter(|other| *other != name) {
        let size = fs::symlink_metadata(account.join(other))?.len() as usize;
        total = total.saturating_add(size.saturating_sub(HEADER) / 4);
    }

    Ok(total)
}

/// Every frame published for `uid`, by output name. Unreadable or malformed frames are skipped.
pub fn read_account(directory: &Path, uid: u32) -> Vec<(String, Image)> {
    let Ok(account) = account_directory(directory, uid, false) else {
        return Vec::new();
    };

    let mut budget = MAX_ACCOUNT_PIXELS;

    stored(&account)
        .unwrap_or_default()
        .into_iter()
        .take(MAX_OUTPUTS)
        .filter_map(|name| {
            let image = read_within(&account.join(&name), budget).ok()?;
            budget -= image.pixels.len();

            Some((name, image))
        })
        .collect()
}

/// Read one stored frame. Only a private regular file of this user with exactly the declared
/// size and opaque pixels is accepted; a link is never followed.
pub fn read(path: &Path) -> io::Result<Image> {
    read_within(path, MAX_PIXELS)
}

/// Like `read`, refusing a frame of more than `budget` pixels before allocating it.
fn read_within(path: &Path, budget: usize) -> io::Result<Image> {
    let mut file = open_regular(path)?;
    let meta = file.metadata()?;

    if meta.uid() != peercred::effective_uid() || meta.mode() & 0o077 != 0 {
        return Err(invalid("owner"));
    }

    let mut head = [0; HEADER];
    file.read_exact(&mut head)?;
    let (width, height) = parse_header(&head)?;
    let size = width * height * 4;

    if width * height > budget {
        return Err(invalid("account total"));
    }

    if meta.len() != (HEADER + size) as u64 {
        return Err(invalid("length"));
    }

    let mut pixels = Vec::with_capacity(width * height);
    opaque_chunks(&mut file, width * height, |chunk| {
        pixels.extend(
            chunk
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| u32::from_le_bytes(*pixel)),
        );
        Ok(())
    })?;

    if file.read(&mut [0])? != 0 {
        return Err(invalid("length"));
    }

    Ok(Image {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests;
