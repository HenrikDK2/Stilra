//! SquashFS (type 2 AppImage) access through `unsquashfs` on the open descriptor.

use std::{fs::File, process::Command};

use crate::{
    appimage_icon::{Entry, Kind, Source},
    appimage_run::{Budget, read_capped, run},
};

/// Largest listing accepted from `unsquashfs`.
const LIST_LIMIT: u64 = 4 << 20;

pub(crate) struct Squashfs<'a> {
    file: &'a File,
    offset: u64,
    budget: Budget,
}

impl<'a> Squashfs<'a> {
    pub fn new(file: &'a File, offset: u64) -> Self {
        Self {
            file,
            offset,
            budget: Budget::new(),
        }
    }

    fn command(&self, literal: bool, mode: &str) -> Command {
        let mut command = Command::new("unsquashfs");
        // Equivalent 16 MiB queue budget on both squashfs-tools 4.6 and 4.7.
        command.args(["-processors", "1", "-data-queue", "8", "-frag-queue", "8"]);

        if literal {
            command.arg("-no-wildcards");
        }

        command
            .args(["-offset", &self.offset.to_string(), mode])
            .arg("/proc/self/fd/0");

        command
    }
}

impl Source for Squashfs<'_> {
    fn list(&mut self, patterns: &[&str], exact: bool) -> Result<Vec<Entry>, String> {
        let mut command = self.command(exact, "-lls");
        command.args(if exact { &patterns[..1] } else { patterns });
        let listing = run(&mut self.budget, command, self.file, |out| {
            read_capped(out, LIST_LIMIT)
        })
        .map_err(|reason| format!("listing: {reason}"))?;

        Ok(String::from_utf8_lossy(&listing)
            .lines()
            .filter_map(parse_line)
            .collect())
    }

    fn read(&mut self, path: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        let mut command = self.command(true, "-cat");
        command.arg(path);

        run(&mut self.budget, command, self.file, |out| {
            read_capped(out, max_bytes)
        })
        .map_err(|reason| format!("read: {reason}"))
    }
}

/// `-lls` line: `perms owner/group size date time squashfs-root/path[ -> target]`.
fn parse_line(line: &str) -> Option<Entry> {
    let mut rest = line;
    let mut head = Vec::with_capacity(5);

    for _ in 0..5 {
        rest = rest.trim_start_matches(' ');
        let end = rest.find(' ')?;
        head.push(&rest[..end]);
        rest = &rest[end..];
    }

    let name = rest.strip_prefix(' ')?.strip_prefix("squashfs-root/")?;
    let size = head[2].parse().ok()?;

    match head[0].as_bytes().first()? {
        b'-' => Some(Entry {
            path: name.to_owned(),
            kind: Kind::File,
            size,
        }),
        b'l' => {
            let (path, target) = name.rsplit_once(" -> ")?;

            Some(Entry {
                path: path.to_owned(),
                kind: Kind::Link(target.to_owned()),
                size,
            })
        }
        _ => None,
    }
}
