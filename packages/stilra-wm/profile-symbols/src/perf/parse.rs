//! Hand-written matchers for the `perf script` output.

/// One `perf script` sample header.
#[derive(Debug, PartialEq)]
pub struct Header<'a> {
    pub name: &'a str,
    pub pid: i64,
    pub tid: i64,
    pub seconds: i128,
    pub nanos: i128,
    pub period: i128,
    pub event: &'a str,
}

fn digits(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_digit).count()
}

fn spaces(text: &str) -> usize {
    text.char_indices()
        .find(|(_, char)| !char.is_whitespace())
        .map_or(text.len(), |(index, _)| index)
}

/// `^\s*(.*?)\s+(\d+)/\s*(\d+)\s+(\d+)\.(\d{9}):\s+(\d+)\s+(\S+):\s*$` on an rstripped line.
pub fn header(line: &str) -> Option<Header<'_>> {
    let line = line.trim_end();

    for (slash, _) in line.match_indices('/') {
        let before = &line[..slash];
        let pid_start = before
            .trim_end_matches(|char: char| char.is_ascii_digit())
            .len();

        if pid_start == slash || !before[..pid_start].ends_with(char::is_whitespace) {
            continue;
        }

        let name = before[..pid_start].trim_end().trim_start();

        if let Some(found) = tail(&line[slash + 1..], name, &before[pid_start..]) {
            return Some(found);
        }
    }

    None
}

fn tail<'a>(rest: &'a str, name: &'a str, pid: &str) -> Option<Header<'a>> {
    let rest = &rest[spaces(rest)..];
    let tid_len = digits(rest);
    let (tid, rest) = rest.split_at(tid_len);
    let gap = spaces(rest);

    if tid_len == 0 || gap == 0 {
        return None;
    }

    let rest = &rest[gap..];
    let seconds_len = digits(rest);
    let (seconds, rest) = rest.split_at(seconds_len);
    let rest = rest.strip_prefix('.')?;
    let nanos_len = digits(rest);

    if seconds_len == 0 || nanos_len != 9 {
        return None;
    }

    let (nanos, rest) = rest.split_at(9);
    let rest = rest.strip_prefix(':')?;
    let gap = spaces(rest);
    let rest = &rest[gap..];
    let period_len = digits(rest);
    let (period, rest) = rest.split_at(period_len);
    let after = spaces(rest);

    if gap == 0 || period_len == 0 || after == 0 {
        return None;
    }

    let event = rest[after..].strip_suffix(':')?;

    if event.is_empty() || event.contains(char::is_whitespace) {
        return None;
    }

    Some(Header {
        name,
        pid: pid.parse().ok()?,
        tid: tid.parse().ok()?,
        seconds: seconds.parse().ok()?,
        nanos: nanos.parse().ok()?,
        period: period.parse().ok()?,
        event,
    })
}

fn is_hex(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `^\s+([0-9a-f]+)\s+(.+) \((.+)\)$` on an rstripped line: `(ip, function, dso)`.
pub fn frame(line: &str) -> Option<(&str, &str, &str)> {
    let line = line.trim_end();
    let lead = spaces(line);

    if lead == 0 {
        return None;
    }

    let rest = &line[lead..];
    let ip_len = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
        .count();
    let (ip, rest) = rest.split_at(ip_len);
    let gap = spaces(rest);

    if ip_len == 0 || gap == 0 {
        return None;
    }

    let inner = rest[gap..].strip_suffix(')')?;
    let split = inner
        .rmatch_indices(" (")
        .find(|(index, _)| *index > 0 && index + 2 < inner.len())?
        .0;

    Some((ip, &inner[..split], &inner[split + 2..]))
}

/// `^(.+)\+0x([0-9a-f]+)$`: `(dso, offset)`.
pub fn dso_offset(dso: &str) -> Option<(&str, i128)> {
    let split = dso.rfind("+0x")?;
    let hex = &dso[split + 3..];

    if split == 0 || !is_hex(hex) {
        return None;
    }

    Some((&dso[..split], i128::from_str_radix(hex, 16).ok()?))
}

/// `^([0-9a-f]{16,128})\s+(/.*)$`: `(build_id, filename)`.
pub fn build_id(line: &str) -> Option<(&str, &str)> {
    let hex_len = line
        .bytes()
        .take_while(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
        .count();
    let gap = spaces(&line[hex_len..]);
    let filename = &line[hex_len + gap..];

    if !(16..=128).contains(&hex_len)
        || gap == 0
        || !filename.starts_with('/')
        || filename.contains('\n')
    {
        return None;
    }

    Some((&line[..hex_len], filename))
}

/// `Build ID: ([0-9a-f]+)` search.
pub fn elf_id(text: &str) -> Option<String> {
    text.match_indices("Build ID: ")
        .find_map(|(index, needle)| {
            let rest = &text[index + needle.len()..];
            let len = rest
                .bytes()
                .take_while(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
                .count();
            (len > 0).then(|| rest[..len].to_owned())
        })
}

/// `^0x[0-9a-f]+$` (addr2line address lines).
pub fn address(line: &str) -> Option<i128> {
    let hex = line.strip_prefix("0x")?;

    if is_hex(hex) {
        i128::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn header_and_frames() {
        let found =
            header("  wm worker 12/  34   5.000000007:   997 software/cpu-clock/u: ").unwrap();
        assert_eq!(found.name, "wm worker");
        assert_eq!(
            (
                found.pid,
                found.tid,
                found.seconds,
                found.nanos,
                found.period
            ),
            (12, 34, 5, 7, 997)
        );
        assert_eq!(found.event, "software/cpu-clock/u");
        assert_eq!(header("wm 12/34 5.000000007: 1 ev:").unwrap().name, "wm");
        assert!(header("12/34 5.000000007: 1 ev:").is_none());
        assert!(header(" 12/34 5.00000007: 1 ev:").is_none());
        assert_eq!(
            frame("\t 7f12 foo (bar) (/lib/x.so+0x10)"),
            Some(("7f12", "foo (bar)", "/lib/x.so+0x10"))
        );
        assert_eq!(dso_offset("/lib/x.so+0x10"), Some(("/lib/x.so", 16)));
        assert_eq!(
            build_id("0123456789abcdef0 /x"),
            Some(("0123456789abcdef0", "/x"))
        );
        assert_eq!(
            elf_id("  Build ID: zz\n  Build ID: ab12\n"),
            Some("ab12".into())
        );
        assert_eq!(address("0x1f"), Some(31));
    }
}
