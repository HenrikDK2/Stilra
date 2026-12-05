//! Where a screenshot goes: `<pictures>/Screenshots/Screenshot from <date> <time>.png`.
//!
//! Generic naming and URI code, candidates for extraction into a shared crate.
use stilra_image::{Image, Png};
use stilra_os::AtomicWrite;

use std::{
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const SUBDIRECTORY: &str = "Screenshots";
const SECONDS_PER_DAY: u64 = 86_400;

/// The folder screenshots are written to.
pub(super) fn folder() -> io::Result<PathBuf> {
    stilra_os::xdg::pictures_dir()
        .map(|pictures| pictures.join(SUBDIRECTORY))
        .ok_or_else(|| io::Error::other("no home directory"))
}

/// Encodes `image` and writes it as a new file in `folder`.
pub(super) fn write(image: &Image, folder: &Path) -> io::Result<PathBuf> {
    let bytes = Png::encode(image).map_err(io::Error::other)?;
    let path = free_name(folder, unix_seconds());

    AtomicWrite::new(&path).without_sync().write(&bytes)?;

    Ok(path)
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// A file name in `folder` that does not exist yet.
fn free_name(folder: &Path, unix_seconds: u64) -> PathBuf {
    let stem = format!("Screenshot from {}", timestamp(unix_seconds));
    let first = folder.join(format!("{stem}.png"));

    if !first.exists() {
        return first;
    }

    (2..)
        .map(|number| folder.join(format!("{stem} ({number}).png")))
        .find(|path| !path.exists())
        .expect("unbounded range")
}

/// `YYYY-MM-DD HH-MM-SS` in UTC.
fn timestamp(unix_seconds: u64) -> String {
    let (year, month, day) = civil_date((unix_seconds / SECONDS_PER_DAY) as i64);
    let seconds = unix_seconds % SECONDS_PER_DAY;

    format!(
        "{year:04}-{month:02}-{day:02} {:02}-{:02}-{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
    )
}

/// Year, month and day of a day count since 1970-01-01 (proleptic Gregorian).
fn civil_date(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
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

    (year, month, day)
}

/// `file://` URI of `path`, percent-encoding everything but unreserved
/// characters and `/`.
pub(super) fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");

    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(*byte as char);
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }

    uri
}
