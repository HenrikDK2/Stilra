//! Write the ring as `samples.jsonl` in the schema of the collector (`stilra-profile start`).
use super::{RING, Row, Source, drm};
use crate::json_string;
use std::io::{self, Write};

fn source(source: Source) -> &'static str {
    match source {
        Source::Stilra => "stilra",
        Source::Component => "component",
        Source::Client => "client",
    }
}

struct Nullable(bool, u64);

impl std::fmt::Display for Nullable {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 {
            write!(out, "{}", self.1)
        } else {
            out.write_str("null")
        }
    }
}

fn process(out: &mut impl Write, row: &Row) -> io::Result<()> {
    let stat = &row.stat;
    let measured = row.pss_mono_ns != 0;
    let split = measured && row.split_valid;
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
    let switches = !matches!(row.source, Source::Client);
    write!(out, r#""threads":[{{"tid":{},"name":"#, row.pid)?;
    json_string(out, &String::from_utf8_lossy(stat.name.as_bytes()))?;
    write!(
        out,
        concat!(
            r#","started":{},"voluntary":{},"involuntary":{},"runqueue_ns":null,"#,
            r#""scheduled":null}}],"thread_count":{},"#,
        ),
        stat.started,
        Nullable(switches, row.voluntary),
        Nullable(switches, row.involuntary),
        stat.threads
    )?;
    write!(
        out,
        concat!(
            r#""io_bytes":{{"read_bytes":null,"write_bytes":null}},"pss_kib":{},"#,
            r#""uss_kib":null,"rss_kib":{},"memory_rollup_kib":{{"Pss_Anon":{},"#,
            r#""Pss_File":{},"Pss_Shmem":{},"Swap":null,"SwapPss":null}},"#,
            r#""memory_mappings":null,"fds":null,"#,
        ),
        Nullable(measured, row.pss),
        row.rss,
        Nullable(split, row.pss_anon),
        Nullable(split, row.pss_file),
        Nullable(split, row.pss_shmem)
    )?;
    drm::write(out, &row.drm)?;

    write!(
        out,
        r#","source":"{}","heavy":{},"tick_cpu_ns":{},"pss_mono_ns":{}}}"#,
        source(row.source),
        row.heavy,
        row.tick_cpu_ns,
        Nullable(measured, row.pss_mono_ns)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::Stat;

    #[test]
    fn distinguishes_measured_zero_from_missing() {
        let mut row = Row {
            mono_ns: 150,
            pid: 1,
            source: Source::Component,
            heavy: true,
            tick_cpu_ns: 0,
            stat: Stat::default(),
            voluntary: 0,
            involuntary: 0,
            rss: 1,
            pss: 0,
            pss_mono_ns: 100,
            split_valid: true,
            pss_anon: 0,
            pss_file: 0,
            pss_shmem: 0,
            drm: drm::Sample::default(),
        };
        let json = |row: &Row| {
            let mut out = Vec::new();
            process(&mut out, row).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert!(json(&row).contains(r#""pss_kib":0,"#));
        assert!(json(&row).contains(r#""pss_mono_ns":100}"#));
        row.pss_mono_ns = 0;
        assert!(json(&row).contains(r#""pss_kib":null,"#));
        assert!(json(&row).contains(r#""pss_mono_ns":null}"#));
        assert!(json(&row).contains(r#""Pss_Anon":null"#));
    }

    #[test]
    fn exports_null_switches_for_clients_and_numeric_for_stilra_and_components() {
        let mut row = Row {
            mono_ns: 150,
            pid: 7,
            source: Source::Client,
            heavy: true,
            tick_cpu_ns: 0,
            stat: Stat::default(),
            voluntary: 12,
            involuntary: 3,
            rss: 1,
            pss: 0,
            pss_mono_ns: 0,
            split_valid: false,
            pss_anon: 0,
            pss_file: 0,
            pss_shmem: 0,
            drm: drm::Sample::default(),
        };
        let json = |row: &Row| {
            let mut out = Vec::new();
            process(&mut out, row).unwrap();
            String::from_utf8(out).unwrap()
        };

        let client = json(&row);
        assert!(
            client.contains(r#""voluntary":null,"involuntary":null,"#),
            "{client}"
        );

        for source in [Source::Stilra, Source::Component] {
            row.source = source;
            let text = json(&row);
            assert!(
                text.contains(r#""voluntary":12,"involuntary":3,"#),
                "{text}"
            );
        }
    }
}
