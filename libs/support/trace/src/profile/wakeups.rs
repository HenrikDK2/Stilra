//! Export of event-loop wakeup counters collected by `stilra_sys::event`.
use super::json_string;
use std::io::{self, Write};

/// Seconds of per-second buckets the counters keep.
const WINDOW_S: u64 = 32;

/// Write `{"pid","component","window_s","sources":[…]}` for this process.
pub fn write_wakeups(out: &mut impl Write, component: &str) -> io::Result<()> {
    write!(out, r#"{{"pid":{},"component":"#, std::process::id())?;
    json_string(out, component)?;
    write!(out, r#","window_s":{WINDOW_S},"sources":["#)?;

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

        write!(out, r#","total":{},"per_second":["#, source.total)?;

        for (bucket, (second, count)) in source.per_second.iter().enumerate() {
            if bucket != 0 {
                out.write_all(b",")?;
            }

            write!(out, "[{second},{count}]")?;
        }

        out.write_all(b"]}")?;
    }

    writeln!(out, "]}}")
}
