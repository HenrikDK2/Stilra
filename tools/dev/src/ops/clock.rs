//! Time stamps of the lead tools: UTC from seconds (no clock crate) and local time via `date`.

use std::process::Command;

/// (year, month, day, hour, minute, second) in UTC.
pub fn utc(seconds: u64) -> (u64, u64, u64, u64, u64, u64) {
    let days = seconds / 86400;
    let rest = seconds % 86400;
    // Civil-from-days (Howard Hinnant), days since 1970-01-01.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;

    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);

    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60)
}

/// `2026-12-10T15:43:01Z`.
pub fn iso(seconds: u64) -> String {
    let (year, month, day, hour, minute, second) = utc(seconds);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// `12-10 15:43Z`.
pub fn short_utc(seconds: u64) -> String {
    let (_, month, day, hour, minute, _) = utc(seconds);

    format!("{month:02}-{day:02} {hour:02}:{minute:02}Z")
}

/// `12-10 15:43` in the local time zone (`strftime("%m-%d %H:%M")`).
pub fn short_local(seconds: u64) -> String {
    Command::new("date")
        .args(["-d", &format!("@{seconds}"), "+%m-%d %H:%M"])
        .output()
        .ok()
        .map(|done| String::from_utf8_lossy(&done.stdout).trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| short_utc(seconds).trim_end_matches('Z').to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_utc() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_781_106_181), "2026-06-10T15:43:01Z");
        assert_eq!(super::short_utc(1_709_164_800), "02-29 00:00Z");
    }
}
