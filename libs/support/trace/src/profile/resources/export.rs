//! Write the ring as `samples.jsonl` in the schema `stilra-profile record` produces.
use super::{RING, Row, Source, procfs::Tag};
use crate::profile::json_string;
use std::io::{self, Write};

fn source(source: Source) -> &'static str {
    match source {
        Source::Stilra => "stilra",
        Source::Component => "component",
        Source::Client => "client",
    }
}

fn map(out: &mut impl Write, slots: &[(Tag, u64); 2], prefix: &str) -> io::Result<()> {
    out.write_all(b"{")?;
    let mut first = true;

    for (tag, value) in slots.iter().filter(|slot| !slot.0.as_bytes().is_empty()) {
        if !first {
            out.write_all(b",")?;
        }

        first = false;
        let key = String::from_utf8_lossy(tag.as_bytes());
        json_string(out, &format!("{prefix}{key}"))?;
        write!(out, ":{value}")?;
    }

    out.write_all(b"}")
}

fn process(out: &mut impl Write, row: &Row) -> io::Result<()> {
    let stat = &row.stat;
    out.write_all(br#"{"name":"#)?;
    json_string(out, &String::from_utf8_lossy(stat.name.as_bytes()))?;
    write!(
        out,
        concat!(
            r#","pid":{},"parent_pid":0,"started":{},"utime":{},"stime":{},"#,
            r#""minor_faults":{},"major_faults":{},"last_cpu":null,"#,
            r#""scheduler_policy":null,"#,
        ),
        row.pid, stat.started, stat.utime, stat.stime, stat.minor_faults, stat.major_faults
    )?;
    write!(out, r#""threads":[{{"tid":{},"name":"#, row.pid)?;
    json_string(out, &String::from_utf8_lossy(stat.name.as_bytes()))?;
    write!(
        out,
        concat!(
            r#","started":{},"voluntary":{},"involuntary":{},"runqueue_ns":null,"#,
            r#""scheduled":null}}],"thread_count":{},"#,
        ),
        stat.started, row.voluntary, row.involuntary, stat.threads
    )?;
    write!(
        out,
        concat!(
            r#""io_bytes":{{"read_bytes":null,"write_bytes":null}},"pss_kib":{},"#,
            r#""uss_kib":null,"rss_kib":{},"memory_rollup_kib":{{"Pss_Anon":{},"#,
            r#""Pss_File":{},"Pss_Shmem":{},"Swap":null,"SwapPss":null}},"#,
            r#""memory_mappings":null,"fds":null,"gpu_engine_ns":"#,
        ),
        row.pss, row.rss, row.pss_anon, row.pss_file, row.pss_shmem
    )?;
    map(out, &row.engines, "rolling/0/")?;
    out.write_all(br#","gpu_memory_bytes":"#)?;
    map(out, &row.memory, "rolling/0/")?;

    write!(
        out,
        r#","source":"{}","heavy":{},"tick_cpu_ns":{}}}"#,
        source(row.source),
        row.heavy,
        row.tick_cpu_ns
    )
}

/// Write one JSON line per tick for rows at or after `cutoff_ns`.
pub fn export(out: &mut impl Write, cutoff_ns: u64) -> io::Result<()> {
    let mut rows: Vec<Row> = {
        let ring = RING.lock().unwrap();
        ring.rows
            .iter()
            .filter(|row| row.mono_ns >= cutoff_ns)
            .copied()
            .collect()
    };

    rows.sort_by_key(|row| row.mono_ns);

    for tick in rows.chunk_by(|a, b| a.mono_ns == b.mono_ns) {
        write!(
            out,
            concat!(
                r#"{{"mono_ns":{},"system":{{"psi":{{}},"cpu_freq_khz":{{}},"load":[],"#,
                r#""energy_domains":{{}}}},"processes":["#,
            ),
            tick[0].mono_ns
        )?;

        for (index, row) in tick.iter().enumerate() {
            if index != 0 {
                out.write_all(b",")?;
            }

            process(out, row)?;
        }

        out.write_all(b"]}\n")?;
    }

    Ok(())
}
