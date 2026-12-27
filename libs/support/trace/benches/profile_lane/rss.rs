pub fn kib(statm: &str, page_size: usize) -> Option<usize> {
    statm
        .split_whitespace()
        .nth(1)?
        .parse::<usize>()
        .ok()?
        .checked_mul(page_size)
        .map(|bytes| bytes / 1024)
}

pub fn read() -> Option<usize> {
    kib(
        &std::fs::read_to_string("/proc/self/statm").ok()?,
        stilra_sys::memory::page_size(),
    )
}

pub fn delta(before: Option<usize>, after: Option<usize>) -> String {
    match (before, after) {
        (Some(a), Some(b)) => format!("{:+} KiB", b as i128 - a as i128),
        _ => "unavailable".into(),
    }
}
