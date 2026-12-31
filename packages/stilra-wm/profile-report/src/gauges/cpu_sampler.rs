//! The `cpu_sampler` section of `profiler.json`: what the in-process CPU sampler holds and what
//! it lost, so a reader can tell a quiet wm from a blind sampler. Counts only, no sample content.
use std::io::{self, Write};
use stilra_trace::profile::{CpuStats, json_string};

/// `"cpu_sampler":{…}`; `None` (no sampler ever started) writes the counters as null.
pub fn write(out: &mut impl Write, stats: Option<&CpuStats>) -> io::Result<()> {
    let Some(stats) = stats else {
        return out.write_all(
            br#""cpu_sampler":{"status":null,"hz":null,"rows":null,"stacks":null,"dropped_rows":null,"lost_samples":null,"uncovered_threads":null,"kernel_included":null,"kernel_samples":null,"running_ns":null}"#,
        );
    };
    let kernel = stats
        .kernel_included
        .map_or("null", |on| if on { "true" } else { "false" });

    out.write_all(br#""cpu_sampler":{"status":"#)?;
    json_string(out, &stats.status)?;
    write!(
        out,
        concat!(
            r#","hz":{},"rows":{},"stacks":{},"dropped_rows":{},"lost_samples":{},"#,
            r#""uncovered_threads":{},"kernel_included":{},"kernel_samples":{},"running_ns":{}}}"#
        ),
        stats.hz,
        stats.rows,
        stats.stacks,
        stats.dropped_rows,
        stats.lost,
        stats.uncovered_threads,
        kernel,
        stats.kernel_rows,
        stats.running_ns
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn text(stats: Option<&CpuStats>) -> String {
        let mut out = Vec::new();
        write(&mut out, stats).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_running_sampler_reports_its_counters() {
        let stats = CpuStats {
            status: "perf, kernel included".into(),
            hz: 199,
            rows: 1200,
            stacks: 80,
            dropped_rows: 5,
            lost: 2,
            uncovered_threads: 1,
            kernel_included: Some(true),
            kernel_rows: 300,
            running_ns: 9_000_000_000,
        };

        assert_eq!(
            text(Some(&stats)),
            concat!(
                r#""cpu_sampler":{"status":"perf, kernel included","hz":199,"rows":1200,"#,
                r#""stacks":80,"dropped_rows":5,"lost_samples":2,"uncovered_threads":1,"#,
                r#""kernel_included":true,"kernel_samples":300,"running_ns":9000000000}"#
            )
        );
    }

    #[test]
    fn no_sampler_reads_null_not_zero() {
        let text = text(None);

        assert!(text.contains(r#""status":null"#));
        assert!(text.contains(r#""lost_samples":null"#));
    }
}
