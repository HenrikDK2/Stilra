//! Export of event-loop wakeup counters collected by `stilra_sys::event`.
use super::json_string;
use std::io::{self, Write};

/// Seconds of per-second buckets the counters keep.
const WINDOW_S: u64 = 32;

/// Write `{"pid","component","window_s","profiler":{…},"sources":[…]}` for this process.
///
/// `rings` is [`super::ring_bytes`] (reserved, resident, occupied), read on the control thread
/// that owns the private lanes; `profiler` is this process's own ring and sampler cost.
pub fn write_wakeups(
    out: &mut impl Write,
    component: &str,
    rings: (usize, usize, usize),
) -> io::Result<()> {
    write!(out, r#"{{"pid":{},"component":"#, std::process::id())?;
    json_string(out, component)?;
    let cost = super::resources::overhead();
    write!(
        out,
        concat!(
            r#","window_s":{},"profiler":{{"ring_bytes_reserved":{},"ring_bytes_resident":{},"#,
            r#""ring_bytes_occupied":{},"sampler":{{"hz":{},"ticks":{},"cpu_ns":{},"#,
            r#""heavy_ticks":{},"heavy_cpu_ns":{},"light_cpu_ns":{},"elapsed_ns":{},"#,
            r#""idle_cpu_ns":{},"idle_elapsed_ns":{}}}}},"#,
            r#""sources":["#
        ),
        WINDOW_S,
        rings.0,
        rings.1,
        rings.2,
        cost.hz,
        cost.ticks,
        cost.cpu_ns,
        cost.heavy_ticks,
        cost.heavy_cpu_ns,
        cost.light_cpu_ns,
        cost.elapsed_ns,
        cost.idle_cpu_ns,
        cost.idle_elapsed_ns
    )?;

    for (index, source) in stilra_sys::event::wakeup_sources().iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"name":"#)?;

        match source.name {
            Some(name) => json_string(out, name)?,
            None if source.token.is_none() => json_string(out, "idle-timeout")?,
            None => out.write_all(b"null")?,
        }

        match source.token {
            Some(token) => write!(out, r#","token":{token}"#)?,
            None => out.write_all(br#","token":null"#)?,
        }

        write!(
            out,
            concat!(
                r#","total":{},"busy_ns":{},"handler_log2_us":{:?},"dispatches":{},"#,
                r#""no_work_dispatches":{},"cpu_ns":{},"cpu_max_ns":{},"cpu_p50_ns":{},"#,
                r#""cpu_p90_ns":{},"cpu_p99_ns":{},"cpu_p999_ns":{},"per_second":["#
            ),
            source.total,
            source.busy_ns,
            source.handled,
            source.cpu.dispatches,
            source.cpu.no_work,
            source.cpu.cpu_ns,
            source.cpu.max_ns,
            source.cpu.p50_ns,
            source.cpu.p90_ns,
            source.cpu.p99_ns,
            source.cpu.p999_ns
        )?;

        for (bucket, (second, count)) in source.per_second.iter().enumerate() {
            if bucket != 0 {
                out.write_all(b",")?;
            }

            write!(out, "[{second},{count}]")?;
        }

        out.write_all(b"]}")?;
    }

    out.write_all(br#"],"timers":["#)?;

    for (index, site) in stilra_sys::event::arm_sites().iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"file":"#)?;
        json_string(out, site.file)?;
        write!(
            out,
            r#","line":{},"token":{},"arms":{},"total_delay_ns":{},"min_delay_ns":{}}}"#,
            site.line, site.token, site.arms, site.total_delay_ns, site.min_delay_ns
        )?;
    }

    writeln!(out, "]}}")
}
