//! Bounded rewrites of whole-file shell reads (`cat A B`, `cat A | head -N`, `sed -n 'A,$p'`,
//! behind any `cd X &&` / `cd X ;` steps). `q` cannot bound these: it prints everything when the
//! text holds "error", "FAILED" or "panic", which source files nearly always do.

use super::hook_bash::LIMIT;
use crate::common::rx::re;
use crate::common::shlex;
use std::path::{Path, PathBuf};

const META: &str = r"[;&<>`$()\n]";

/// A shell read split into the leading `cd` steps, the directory they reach and the rest.
pub struct Split {
    pub prefix: String,
    pub cwd: PathBuf,
    pub rest: String,
}

/// Leading `cd DIR &&` / `cd DIR ;` steps (plain words only) kept apart from the command.
pub fn split_cd(command: &str, cwd: &Path) -> Split {
    let step = re(r"(?s)^(\s*cd\s+([^\s;&|$~`'()]+)\s*(?:&&|;)\s*)(.+)$");
    let (mut prefix, mut dir, mut rest) = (String::new(), cwd.to_path_buf(), command.to_string());

    while let Some(c) = step.captures(&rest) {
        prefix.push_str(&c[1]);
        dir = dir.join(&c[2]);
        rest = c[3].to_string();
    }

    Split {
        prefix,
        cwd: dir,
        rest,
    }
}

/// A plain `cat [FLAGS] FILES [| head -N]`: flags, files and the line cap.
pub struct Cat {
    pub flags: Vec<String>,
    pub files: Vec<String>,
    pub cap: usize,
}

pub fn parse_cat(rest: &str) -> Option<Cat> {
    let (body, tail) = match rest.split_once('|') {
        Some((body, tail)) => (body, Some(tail.trim())),
        None => (rest, None),
    };

    if re(META).is_match(body) || tail.is_some_and(|t| t.contains('|')) {
        return None;
    }

    let cap = match tail {
        None => LIMIT,
        Some(t) => re(r"^head\s+(?:-n\s*|-)(\d+)$")
            .captures(t)?
            .get(1)?
            .as_str()
            .parse::<usize>()
            .ok()?
            .min(LIMIT),
    };
    let toks = shlex::split_strict(body)?;

    (toks.first().map(String::as_str) == Some("cat")).then_some(())?;

    let (flags, files): (Vec<String>, Vec<String>) = toks[1..]
        .iter()
        .cloned()
        .partition(|t| t.starts_with('-') && t != "-");

    (!files.is_empty() && !files.iter().any(|f| f == "-")).then_some(Cat { flags, files, cap })
}

/// A file word for the new command: globs stay live, everything else is quoted.
fn word(file: &str) -> String {
    let glob = file.contains(['*', '?', '[']) && !file.contains([' ', '\'', '"', '$']);

    if glob {
        file.to_string()
    } else {
        shlex::quote(file)
    }
}

/// The bounded form of a cat read: all files together stay within `cap` lines.
pub fn bounded_cat(cat: &Cat) -> String {
    let files: Vec<String> = cat.files.iter().map(|f| word(f)).collect();
    let files = files.join(" ");
    let cap = cat.cap;

    let glob = cat.files.iter().any(|f| f.contains(['*', '?', '[']));

    if cat.flags.is_empty() && cat.files.len() == 1 && !glob {
        format!("head -n {cap} {files}")
    } else if cat.flags.is_empty() {
        format!("tail -n +1 {files} | head -n {cap}")
    } else {
        format!("cat {} {files} | head -n {cap}", cat.flags.join(" "))
    }
}

/// `sed -n 'A,$p' FILE` or a range over `LIMIT` lines, clamped to `LIMIT` lines from `A`.
pub fn clamped_sed(rest: &str) -> Option<String> {
    if re(r"[;&<>`()\n|]|\$\(").is_match(rest) {
        return None;
    }

    let toks = shlex::split_strict(rest)?;

    if toks.first().map(String::as_str) != Some("sed") {
        return None;
    }

    let flags: Vec<&String> = toks[1..].iter().filter(|t| t.starts_with('-')).collect();
    let args: Vec<&String> = toks[1..].iter().filter(|t| !t.starts_with('-')).collect();

    if flags.len() != 1 || flags[0] != "-n" || args.len() != 2 {
        return None;
    }

    let script = args[0].replace(' ', "");
    let range = re(r"^(\d+),(\d+|\$)p$").captures(&script)?;
    let start: usize = range[1].parse().ok()?;
    let end = range[2].parse::<usize>().unwrap_or(usize::MAX);

    (end.saturating_sub(start) >= LIMIT)
        .then(|| format!("sed -n '{start},{}p' {}", start + LIMIT - 1, word(args[1])))
}

pub const NOTE: &str = "read bounded to the first 400 lines in total. More: Read with \
offset/limit, `just ctx outline|show`, `just section FILE HEADING` or the Grep tool.";
