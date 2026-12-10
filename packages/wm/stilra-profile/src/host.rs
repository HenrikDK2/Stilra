//! Host facts and Python standard-library equivalents the capture side needs (`os`, `tempfile`,
//! `uuid`, `datetime`, `shutil.which`, OSError text).

use crate::json::Value;
use crate::obj;
use std::fs;
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// `contract.SCHEMA_VERSION`.
pub const SCHEMA_VERSION: i64 = 1;
/// `contract.CLOCK_DOMAIN`.
pub const CLOCK_DOMAIN: &str = "linux-clock-monotonic";
/// `os.sysconf("SC_CLK_TCK")`: USER_HZ is fixed at 100 by the Linux x86_64 ABI.
pub const TICKS: i64 = 100;

/// `os.getuid()`.
pub fn uid() -> u32 {
    fs::metadata("/proc/self").map_or(u32::MAX, |metadata| metadata.uid())
}

/// `os.uname().release`.
pub fn os_release() -> String {
    fs::read_to_string("/proc/sys/kernel/osrelease")
        .map_or_else(|_| String::new(), |text| text.trim().to_owned())
}

pub fn boot_id() -> Option<String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|text| text.trim().to_owned())
}

/// `n` bytes from the kernel's random source.
pub fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;

    Ok(bytes)
}

/// `uuid.uuid4().hex`.
pub fn uuid4_hex() -> io::Result<String> {
    let mut bytes = random_bytes::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `evidence.identity()`.
// TODO dedupe: evidence::identity
pub fn identity() -> io::Result<Value> {
    Ok(obj! {
        "schema_version" => SCHEMA_VERSION,
        "clock_domain" => CLOCK_DOMAIN,
        "capture_id" => uuid4_hex()?,
        "boot_id" => boot_id(),
    })
}

/// `tempfile.mkdtemp(prefix=prefix, dir=directory)`: a fresh 0700 directory.
pub fn mkdtemp(prefix: &str, directory: &Path) -> io::Result<PathBuf> {
    const CHARACTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let directory = std::path::absolute(directory)?;

    for _ in 0..100 {
        let name: String = random_bytes::<8>()?
            .iter()
            .map(|byte| CHARACTERS[usize::from(*byte) % CHARACTERS.len()] as char)
            .collect();
        let path = directory.join(format!("{prefix}{name}"));

        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(os_error(error, &path)),
        }
    }

    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No usable temporary directory name found",
    ))
}

/// `datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")`.
pub fn utc_stamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;

    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// `Path.home()`.
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// `shutil.which(name)`.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| {
            fs::metadata(candidate).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
}

/// Python `str(PurePosixPath(text))`: `.` components and repeated separators dropped.
pub fn normalized(path: &Path) -> PathBuf {
    let result: PathBuf = path
        .components()
        .filter(|part| *part != Component::CurDir)
        .collect();

    if result.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        result
    }
}

/// Python `str(OSError)` without a file name: `[Errno N] text`.
pub fn errno_text(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => {
            let text = error.to_string();
            let text = text
                .strip_suffix(&format!(" (os error {code})"))
                .unwrap_or(&text)
                .to_owned();
            format!("[Errno {code}] {text}")
        }
        None => error.to_string(),
    }
}

/// Re-label an OS error the way Python prints it with a file name:
/// `[Errno 2] No such file or directory: '/path'`.
pub fn os_error(error: io::Error, path: &Path) -> io::Error {
    if error.raw_os_error().is_none() {
        return error;
    }

    let text = format!(
        "{}: {}",
        errno_text(&error),
        crate::py::repr_str(&path.to_string_lossy())
    );

    io::Error::new(error.kind(), text)
}

/// Python `ValueError(text)` as it reaches the CLI's `stilra-profile: {error}`.
pub fn value_error(text: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text.into())
}

/// The names in `directory` (unsorted, `os.scandir` order); empty when unreadable.
pub fn names(directory: &Path) -> Vec<String> {
    fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// `shutil.rmtree(path, ignore_errors=True)`.
pub fn remove_tree(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

/// Python `time.sleep(seconds)` on a stilra-sys timer, so a virtual clock can skip it.
pub fn pause(duration: Duration) {
    let Ok(timer) = stilra_sys::event::Timer::new() else {
        return;
    };

    if timer
        .set(u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX))
        .is_ok()
    {
        let _ = stilra_sys::event::wait_readable(timer.as_fd(), duration);
    }
}

/// Monotonic nanoseconds `after` from now.
pub fn deadline_ns(after: Duration) -> u64 {
    stilra_sys::time::monotonic_ns() + u64::try_from(after.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_and_uuid_shapes() {
        let stamp = utc_stamp();
        assert_eq!(stamp.len(), 16);
        assert!(stamp.starts_with("20") && stamp.ends_with('Z') && stamp.as_bytes()[8] == b'T');
        let uuid = uuid4_hex().unwrap();
        assert_eq!(uuid.len(), 32);
        assert_eq!(&uuid[12..13], "4");
    }

    #[test]
    fn python_error_text() {
        let error = io::Error::from_raw_os_error(2);
        assert_eq!(
            os_error(error, Path::new("/x/report.json")).to_string(),
            "[Errno 2] No such file or directory: '/x/report.json'"
        );
        assert_eq!(normalized(Path::new("./a//b/")), PathBuf::from("a/b"));
        assert_eq!(normalized(Path::new("./")), PathBuf::from("."));
    }
}
