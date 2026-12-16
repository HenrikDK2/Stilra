//! Name memory pressure as the cause when a run dies, instead of a bare broken pipe.
use std::fs;

/// The kernel's cumulative OOM-kill count, if it exposes one.
pub(super) fn kills() -> Option<u64> {
    let vmstat = fs::read_to_string("/proc/vmstat").ok()?;
    parse(&vmstat)
}

fn parse(vmstat: &str) -> Option<u64> {
    vmstat
        .lines()
        .find_map(|line| line.strip_prefix("oom_kill "))
        .and_then(|count| count.trim().parse().ok())
}

/// The failure with a memory-pressure note when the kernel killed processes meanwhile.
pub(super) fn explain(error: String, before: Option<u64>) -> String {
    match (before, kills()) {
        (Some(before), Some(now)) if now > before => format!(
            "{error}\nmemory pressure: the kernel OOM-killed {} process(es) during the run \
             (see `dmesg | grep -i 'out of memory'` for names). Use a smaller mix such as \
             `--windows 40 --firefox 1` or a machine with more RAM; this is not a desktop failure.",
            now - before
        ),
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_counter() {
        assert_eq!(parse("nr_free_pages 3\noom_kill 7\npgfault 1\n"), Some(7));
        assert_eq!(parse("nr_free_pages 3\n"), None);
    }

    #[test]
    fn unchanged_counter_keeps_the_error() {
        assert_eq!(explain("boom".into(), kills()), "boom");
        assert_eq!(explain("boom".into(), None), "boom");
    }
}
