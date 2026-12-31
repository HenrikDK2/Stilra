//! Host facts and small system helpers the capture side needs (`os`, `tempfile`,
//! `uuid`, `datetime`, `shutil.which`, OSError text).

use crate::json::Value;
use crate::obj;
use std::fmt::Write;
use std::fs;
use std::io::{self, Read};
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

    let mut hex = String::with_capacity(32);

    for byte in bytes {
        // Writing to a `String` cannot fail.
        write!(hex, "{byte:02x}").unwrap_or_default();
    }

    Ok(hex)
}

/// `evidence.identity()`.
pub fn identity() -> io::Result<Value> {
    Ok(obj! {
        "schema_version" => SCHEMA_VERSION,
        "clock_domain" => CLOCK_DOMAIN,
        "capture_id" => uuid4_hex()?,
        "boot_id" => boot_id(),
    })
}

/// Reject a single path segment (e.g. `--label`, `WAYLAND_DISPLAY`, or file name)
/// that is empty or could traverse directories.
pub fn validate_name(value: &str, kind: &str) -> io::Result<()> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\0')
        || value.contains("..")
    {
        return Err(value_error(format!("invalid {kind}: {value:?}")));
    }

    Ok(())
}

/// Reject a temporary-directory prefix that could traverse out of its parent directory.
pub fn validate_prefix(prefix: &str) -> io::Result<()> {
    if prefix == "."
        || prefix == ".."
        || prefix.contains('/')
        || prefix.contains('\0')
        || prefix.contains("..")
    {
        return Err(value_error(format!("invalid directory prefix: {prefix:?}")));
    }

    Ok(())
}

/// Create `directory` (and missing parents) with mode `0o700`, and verify it is a
/// real directory (never a symlink) owned by this user.
pub fn create_private_dir(directory: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)
        .map_err(|error| os_error(error, directory))?;

    let metadata = fs::symlink_metadata(directory).map_err(|error| os_error(error, directory))?;

    if !metadata.file_type().is_dir() {
        return Err(value_error(format!(
            "refusing non-directory or symlink path: {}",
            directory.display()
        )));
    }

    if metadata.uid() != uid() {
        return Err(value_error(format!(
            "refusing directory not owned by current user: {}",
            directory.display()
        )));
    }

    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(value_error(format!(
            "refusing group- or world-accessible directory: {}",
            directory.display()
        )));
    }

    Ok(())
}

/// `tempfile.mkdtemp(prefix=prefix, dir=directory)`: a fresh 0700 directory.
pub fn mkdtemp(prefix: &str, directory: &Path) -> io::Result<PathBuf> {
    const CHARACTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    validate_prefix(prefix)?;
    let directory = std::path::absolute(directory)?;

    for _ in 0..100 {
        let name: String = random_bytes::<8>()?
            .iter()
            .map(|byte| CHARACTERS[usize::from(*byte) % CHARACTERS.len()] as char)
            .collect();
        let path = directory.join(format!("{prefix}{name}"));

        if path.parent() != Some(directory.as_path()) {
            return Err(value_error(format!(
                "temporary directory escaped parent: {}",
                path.display()
            )));
        }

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

    stilra_sys::fs::find_executable(name, std::env::split_paths(&path))
}

/// `.` components and repeated separators dropped.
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

/// An OS error as `[Errno N] text`.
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

/// Add the file name to an OS error:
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

/// Invalid input, as the command line reports it: `stilra-profile: {error}`.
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

/// Best-effort `rm -r`: a tree that stays behind is logged, a missing one is fine.
pub fn remove_tree(path: &Path) {
    if let Err(error) = fs::remove_dir_all(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        stilra_log::warn!("profile", "cannot remove {}: {error}", path.display());
    }
}

/// Sleep on a stilra-sys timer, so a virtual clock can skip it.
pub fn pause(duration: Duration) {
    if let Err(error) = stilra_sys::event::Timer::sleep(duration) {
        stilra_log::warn!("profile", "cannot wait {duration:?}: {error}");
    }
}

/// Monotonic nanoseconds `after` from now.
pub fn deadline_ns(after: Duration) -> u64 {
    stilra_sys::time::monotonic_ns() + u64::try_from(after.as_nanos()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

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

    #[test]
    fn mkdtemp_rejects_traversal_prefixes_and_sets_private_mode() {
        let root = std::env::temp_dir().join(format!("stilra-profile-host-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        create_private_dir(&root).unwrap();

        for bad in [".", "..", "../escape", "a/b", "x..y", "a\0b"] {
            assert!(
                mkdtemp(bad, &root).is_err(),
                "prefix {bad:?} must be rejected"
            );
        }

        let created = mkdtemp("ok-", &root).unwrap();
        assert_eq!(created.parent(), Some(root.as_path()));
        let mode = fs::symlink_metadata(&created).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn create_private_dir_rejects_symlinks_and_sets_0700() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("stilra-profile-priv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let real = root.join("real");
        create_private_dir(&real).unwrap();
        assert_eq!(
            fs::symlink_metadata(&real).unwrap().permissions().mode() & 0o777,
            0o700
        );

        let link = root.join("link");
        symlink(&real, &link).unwrap();
        assert!(
            create_private_dir(&link).is_err(),
            "symlink directory must be rejected"
        );

        let shared = root.join("shared");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            create_private_dir(&shared).is_err(),
            "group/world-accessible directory must be rejected"
        );
        let _ = fs::remove_dir_all(&root);
    }
}
