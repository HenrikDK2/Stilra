//! Small replayable inputs recorded by `bench-stress --fixtures DIR` (synthetic workload only).
//!
//! One text file per stream, `DIR/NAME.fix`:
//!
//! ```text
//! stilra-fixture 1 NAME
//! # comments and blank lines are ignored
//! AT_MS KIND FIELD...
//! ```
//!
//! `AT_MS` is milliseconds since the recorded run started (0 for static data such as a directory
//! tree). Fields are separated by single spaces; `%`, space, tab, CR and LF inside a field are
//! written as `%25`, `%20`, `%09`, `%0D`, `%0A`. Streams, with their kinds and fields:
//!
//! - `input`: `key COMBO` and `pointer move X Y | drag left X Y | button left up` (wm input events).
//! - `commits`: `commit CLIENT KIND WxH BUFFER_SCALE CONTENT SHADOW` (client buffer commits, full damage).
//! - `wakeups`: `timer SOURCE PERIOD_MS` (periodic sources) and `sleep SOURCE MS` (one-off pauses).
//! - `files-tree`: `dir PATH` and `file PATH BYTES`, relative to the tree root.
//! - `panel`: `update SERVICE MEMBER ARGS...` (panel service updates, in send order).
//!
//! Benches call `stilra_fixtures::load("commits")`; the directory is `$STILRA_FIXTURES`, else the
//! nearest `.target/fixtures` above the working directory.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

#[cfg(test)]
mod tests;

const MAGIC: &str = "stilra-fixture 1";

/// One recorded event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub at_ms: u64,
    pub kind: String,
    pub fields: Vec<String>,
}

impl Record {
    pub fn new(at_ms: u64, kind: &str, fields: &[&str]) -> Self {
        Self {
            at_ms,
            kind: kind.to_owned(),
            fields: fields.iter().map(|f| (*f).to_owned()).collect(),
        }
    }
}

/// Stream names are file stems: 1-32 characters of `[a-z0-9-]`.
pub fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn escape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    for c in field.chars() {
        match c {
            '%' | ' ' | '\t' | '\r' | '\n' => {
                let _ = write!(out, "%{:02X}", c as u8);
            }
            _ => out.push(c),
        }
    }
    out
}

fn unescape(field: &str) -> Result<String, String> {
    let mut out = Vec::with_capacity(field.len());
    let bytes = field.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = field.get(at + 1..at + 3).ok_or("truncated %-escape")?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| "bad %-escape")?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "field is not UTF-8".into())
}

/// The file text of stream `name`.
pub fn render(name: &str, records: &[Record]) -> String {
    assert!(
        records.iter().all(|r| !r.kind.is_empty()),
        "empty fixture kind"
    );
    let mut text = format!("{MAGIC} {name}\n");
    for record in records {
        let _ = write!(text, "{} {}", record.at_ms, escape(&record.kind));
        for field in &record.fields {
            let _ = write!(text, " {}", escape(field));
        }
        text.push('\n');
    }
    text
}

/// Parse a stream written by [`render`]; errors name the 1-based line.
pub fn parse(name: &str, text: &str) -> Result<Vec<Record>, String> {
    let mut lines = text.lines().enumerate();
    match lines.next() {
        Some((_, head)) if head == format!("{MAGIC} {name}") => {}
        _ => return Err(format!("line 1: expected `{MAGIC} {name}`")),
    }
    let mut records = Vec::new();
    for (index, line) in lines {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |why: &str| format!("line {}: {why}", index + 1);
        let mut words = line.split(' ');
        let at_ms = words
            .next()
            .and_then(|w| w.parse().ok())
            .ok_or_else(|| at("expected AT_MS"))?;
        let kind = words
            .next()
            .filter(|w| !w.is_empty())
            .ok_or_else(|| at("expected KIND"))?;
        let fields = words
            .map(|w| unescape(w).map_err(|e| at(&e)))
            .collect::<Result<_, _>>()?;
        records.push(Record {
            at_ms,
            kind: unescape(kind).map_err(|e| at(&e))?,
            fields,
        });
    }
    Ok(records)
}

fn path(dir: &Path, name: &str) -> io::Result<PathBuf> {
    if !valid_name(name) {
        return Err(io::Error::other(format!("bad fixture name {name:?}")));
    }
    Ok(dir.join(format!("{name}.fix")))
}

/// Write stream `name` into `dir` (created if missing).
pub fn write(dir: &Path, name: &str, records: &[Record]) -> io::Result<()> {
    let file = path(dir, name)?;
    if let Some(index) = records.iter().position(|r| r.kind.is_empty()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("line {}: expected KIND", index + 2),
        ));
    }

    fs::create_dir_all(dir)?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut output = fs::File::create_new(&temp)?;
    let publish = || {
        io::Write::write_all(&mut output, render(name, records).as_bytes())?;
        output.sync_all()?;
        fs::rename(&temp, file)
    };
    publish().inspect_err(|_| {
        if let Err(error) = fs::remove_file(&temp) {
            eprintln!("cleanup {}: {error}", temp.display());
        }
    })
}

pub fn load_from(dir: &Path, name: &str) -> io::Result<Vec<Record>> {
    let file = path(dir, name)?;
    let text = fs::read_to_string(&file)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", file.display())))?;
    parse(name, &text).map_err(|e| io::Error::other(format!("{}: {e}", file.display())))
}

/// `$STILRA_FIXTURES`, else the nearest `.target/fixtures` at or above the working directory.
pub fn dir() -> PathBuf {
    if let Some(dir) = env::var_os("STILRA_FIXTURES").filter(|v| !v.is_empty()) {
        return dir.into();
    }
    let start = env::current_dir().unwrap_or_default();
    start
        .ancestors()
        .map(|a| a.join(".target/fixtures"))
        .find(|d| d.is_dir())
        .unwrap_or_else(|| start.join(".target/fixtures"))
}

/// Load stream `name` from [`dir`]; panics with the cause and the recording command, for benches.
pub fn load(name: &str) -> Vec<Record> {
    load_from(&dir(), name).unwrap_or_else(|e| {
        panic!("{e}\nrecord fixtures with: just bench-stress --quick --fixtures .target/fixtures")
    })
}
