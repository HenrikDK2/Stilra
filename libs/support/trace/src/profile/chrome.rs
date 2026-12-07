use super::{Sample, Snapshot, contract};
use std::fs;
use std::io::{self, Write};

/// Write a JSON string without allocating an escaped copy.
pub fn json_string(output: &mut impl Write, value: &str) -> io::Result<()> {
    output.write_all(b"\"")?;

    for character in value.chars() {
        match character {
            '"' => output.write_all(b"\\\"")?,
            '\\' => output.write_all(b"\\\\")?,
            '\0'..='\u{1f}' => write!(output, "\\u{:04x}", u32::from(character))?,
            _ => output.write_all(character.encode_utf8(&mut [0; 4]).as_bytes())?,
        }
    }

    output.write_all(b"\"")
}

impl Snapshot {
    /// Export Chrome Trace Event JSON using Linux monotonic microseconds.
    pub fn write_chrome(&self, mut output: impl Write) -> io::Result<()> {
        output.write_all(br#"{"traceEvents":["#)?;
        let pid = std::process::id();

        for (index, sample) in self.samples().iter().enumerate() {
            if index != 0 {
                output.write_all(b",")?;
            }

            event(&mut output, pid, sample)?;
        }

        let start = super::exit::process_start_ticks()
            .map_or_else(|_| "null".into(), |ticks| ticks.to_string());
        let (begin, end, copy) = self.window();
        write!(
            output,
            r#"],"displayTimeUnit":"ns","droppedEvents":{},"overwrittenEvents":{},"#,
            self.dropped(),
            self.overwritten(),
        )?;
        write!(output, r#""processId":{pid},"processStartTicks":{start},"#)?;
        write!(
            output,
            r#""profile":{{"schema_version":{},"clock_domain":"{}","#,
            contract::SCHEMA_VERSION,
            contract::CLOCK_DOMAIN,
        )?;
        write!(
            output,
            r#""start_ns":{begin},"end_ns":{end},"snapshot_copy_ns":{copy},"#,
        )?;
        write!(output, r#""lane_exhausted":{},"boot_id":"#, self.dropped(),)?;

        match fs::read_to_string("/proc/sys/kernel/random/boot_id") {
            Ok(boot) => json_string(&mut output, boot.trim())?,
            Err(_) => output.write_all(b"null")?,
        }

        output.write_all(b"}}\n")
    }
}

fn event(output: &mut impl Write, pid: u32, sample: &Sample) -> io::Result<()> {
    write!(
        output,
        r#"{{"pid":{pid},"tid":{},"ts":{}.{:03},"name":"#,
        sample.thread,
        sample.timestamp_ns / 1000,
        sample.timestamp_ns % 1000
    )?;
    json_string(output, sample.name)?;

    if let Some(ns) = sample.duration_ns {
        write!(output, r#","ph":"X","dur":{}.{:03}"#, ns / 1000, ns % 1000)?;
    } else if sample.counter {
        output.write_all(br#","ph":"C""#)?;
    } else {
        output.write_all(br#","ph":"i","s":"t""#)?;
    }

    let [value, arg1, arg2, arg3] = sample.args;

    if sample.counter && sample.name.starts_with("memory:") {
        write!(
            output,
            r#","args":{{"value":{value},"id":{arg1},"width":{arg2},"height":{arg3}}}}}"#
        )
    } else if sample.counter {
        write!(output, r#","args":{{"value":{value}}}}}"#)
    } else {
        write!(
            output,
            r#","args":{{"arg0":{value},"arg1":{arg1},"arg2":{arg2},"arg3":{arg3}}}}}"#
        )
    }
}
