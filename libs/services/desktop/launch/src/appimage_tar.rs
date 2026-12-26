//! Read DwarFS and ISO 9660 AppImages via bounded ustar streams.
//!
//! The extractor writes a ustar stream to its stdout, never files. The stream is parsed
//! in memory: entry names are only map keys, regular files over the byte bound are
//! skipped unread, and the whole stream is bounded in bytes and time.

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read},
    process::Command,
};

use crate::{
    appimage_icon::{Entry, Kind, Source},
    appimage_run::{Budget, run},
};

/// Maximum tar data across all tool runs for one lookup.
const STREAM_LIMIT: u64 = 96 << 20;

#[derive(Clone, Copy)]
pub(crate) enum Format {
    Dwarfs,
    Iso,
}

pub(crate) struct TarSource<'a> {
    format: Format,
    file: &'a File,
    keep: u64,
    budget: Budget,
    remaining: u64,
    data: HashMap<String, Vec<u8>>,
}

impl<'a> TarSource<'a> {
    pub fn new(file: &'a File, keep: u64, format: Format) -> Self {
        Self {
            file,
            format,
            budget: Budget::new(),
            remaining: STREAM_LIMIT,
            keep: keep.max(64 << 10),
            data: HashMap::new(),
        }
    }
}

impl Format {
    fn command(self, patterns: &[&str]) -> Command {
        if matches!(self, Self::Iso) {
            // Copy matching archive entries straight to stdout. Only the open image
            // descriptor follows @, never an archive-supplied filename.
            let mut command = Command::new("bsdtar");
            command.args(["-cf", "-", "--format", "ustar"]);
            for pattern in patterns {
                command.arg(format!("--include={pattern}"));
            }
            command.arg("@/proc/self/fd/0");
            return command;
        }

        let mut command = Command::new("dwarfsextract");
        command.args([
            "-i",
            "/proc/self/fd/0",
            "-O",
            "auto",
            "-o",
            "-",
            "-f",
            "ustar",
            "-n",
            "1",
            "-s",
            "64m",
            "--continue-on-error",
            "--log-level",
            "error",
        ]);

        for pattern in patterns {
            command.args(["--pattern", pattern]);
        }

        command
    }
}

impl Source for TarSource<'_> {
    fn list(&mut self, patterns: &[&str], exact: bool) -> Result<Vec<Entry>, String> {
        let patterns = if exact { &patterns[..1] } else { patterns };

        if exact && patterns[0].contains(['*', '?', '[', ']', '\\']) {
            return Err("path has glob characters".into());
        }

        let command = self.format.command(patterns);
        let keep = self.keep;
        let tar = run(&mut self.budget, command, self.file, |out| {
            parse_tar(out, keep, &mut self.remaining)
        })
        .map_err(|reason| format!("extract: {reason}"))?;
        let mut entries = Vec::new();

        for (entry, bytes) in tar {
            if let Some(bytes) = bytes {
                self.data.insert(entry.path.clone(), bytes);
            }

            entries.push(entry);
        }

        Ok(entries)
    }

    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        match self.data.remove(path) {
            Some(bytes) if bytes.len() as u64 <= max_bytes => Ok(bytes),
            Some(_) => Err("over size limit".into()),
            None => Err("no file data".into()),
        }
    }
}

type Parsed = Vec<(Entry, Option<Vec<u8>>)>;

/// Regular files and symlinks of a ustar stream; `None` when it passes `STREAM_LIMIT`.
fn parse_tar(input: &mut dyn Read, keep: u64, remaining: &mut u64) -> io::Result<Option<Parsed>> {
    let mut parsed = Vec::new();
    let mut header = [0u8; 512];

    loop {
        match read_block(input, &mut header)? {
            0 => return Ok(Some(parsed)),
            512 if header.iter().all(|byte| *byte == 0) => return Ok(Some(parsed)),
            512 => {}
            _ => return Ok(None),
        }

        let size = octal(&header[124..136]);
        let padded = size.div_ceil(512) * 512;
        let Some(left) = remaining.checked_sub(512 + padded) else {
            *remaining = 0;
            return Ok(None);
        };
        *remaining = left;

        let name = text(&header[0..100]);

        let path = match (&header[257..262] == b"ustar", text(&header[345..500])) {
            (true, prefix) if !prefix.is_empty() => format!("{prefix}/{name}"),
            _ => name,
        };

        let path = path
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_owned();
        let kind = header[156];

        if (kind == b'0' || kind == 0) && size <= keep {
            let mut bytes = vec![0; size as usize];
            input.read_exact(&mut bytes)?;
            skip(input, padded - size)?;
            let entry = Entry {
                path,
                kind: Kind::File,
                size,
            };

            parsed.push((entry, Some(bytes)));
        } else {
            skip(input, padded)?;

            match kind {
                b'0' | 0 => {
                    let entry = Entry {
                        path,
                        kind: Kind::File,
                        size,
                    };

                    parsed.push((entry, None));
                }
                b'2' => {
                    let target = text(&header[157..257]);
                    parsed.push((
                        Entry {
                            path,
                            kind: Kind::Link(target),
                            size,
                        },
                        None,
                    ));
                }
                _ => {}
            }
        }
    }
}

fn read_block(input: &mut dyn Read, block: &mut [u8; 512]) -> io::Result<usize> {
    let mut filled = 0;

    while filled < block.len() {
        match input.read(&mut block[filled..])? {
            0 => break,
            count => filled += count,
        }
    }

    Ok(filled)
}

fn skip(input: &mut dyn Read, count: u64) -> io::Result<()> {
    io::copy(&mut input.take(count), &mut io::sink()).map(|_| ())
}

fn text(field: &[u8]) -> String {
    let end = field
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(field.len());

    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn octal(field: &[u8]) -> u64 {
    let digits = text(field);

    u64::from_str_radix(digits.trim(), 8).unwrap_or(0)
}
