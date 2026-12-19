//! Use binutils to interpret perf file offsets against matching split DWARF.

use crate::perf::{Frame, Sample, command, splitlines, valid_module_path};
use crate::report::progress::{Scope, Stage};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt::{LowerHex, Write};
use std::path::{Path, PathBuf};

/// One lowercase hex address per line, as `addr2line` reads them on stdin.
pub fn hex_lines<T: LowerHex>(addresses: &[T]) -> String {
    let mut input = String::with_capacity(addresses.len() * 9);

    for address in addresses {
        let _ = writeln!(input, "{address:x}");
    }

    input
}

/// Python `int(field, 16)` (an optional `0x` prefix).
fn hex(field: &str) -> Option<i128> {
    let digits = field
        .strip_prefix("0x")
        .or_else(|| field.strip_prefix("0X"))
        .unwrap_or(field);
    i128::from_str_radix(digits, 16).ok()
}

/// Python `load_segments`: executable LOAD file offsets → `(end offset, virtual address)`.
pub fn load_segments(binary: &Path) -> BTreeMap<i128, (i128, i128)> {
    if !valid_module_path(binary) {
        return BTreeMap::new();
    }

    let result = command(
        &[
            OsStr::new("readelf"),
            OsStr::new("-Wl"),
            OsStr::new("--"),
            binary.as_os_str(),
        ],
        None,
    );
    let mut segments = BTreeMap::new();

    for line in splitlines(&result.stdout) {
        let fields: Vec<&str> = line.split_whitespace().collect();

        if fields.first() == Some(&"LOAD")
            && fields.len() >= 8
            && fields[6..fields.len() - 1].contains(&"E")
        {
            let numbers: Option<Vec<i128>> = fields[1..5].iter().map(|field| hex(field)).collect();

            if let Some([offset, address, _, size]) = numbers.as_deref() {
                segments.insert(*offset, (offset + size, *address));
            }
        }
    }

    segments
}

/// Python `bisect_right(starts, offset) - 1` lookup: the virtual address of a file offset.
pub fn virtual_address(segments: &BTreeMap<i128, (i128, i128)>, offset: i128) -> Option<i128> {
    let (base, (finish, address)) = segments.range(..=offset).next_back()?;
    (offset < *finish).then(|| address + offset - base)
}

/// Python `inline_names`: inline chains by file offset, innermost first, or a problem.
fn inline_names(
    binary: &Path,
    debug: &Path,
    offsets: &HashSet<i128>,
    progress: &Scope<'_>,
) -> (HashMap<i128, Vec<String>>, Option<String>) {
    if !valid_module_path(binary) || !valid_module_path(debug) {
        return (HashMap::new(), Some("invalid symbol module path".into()));
    }

    let segments = progress.run(Stage::ElfSegments, || load_segments(binary));
    let mut lookup: HashMap<i128, i128> = HashMap::new();
    let mut order = Vec::new();

    for offset in offsets {
        if let Some(address) = virtual_address(&segments, *offset)
            && lookup.insert(address, *offset).is_none()
        {
            order.push(address);
        }
    }

    if lookup.is_empty() {
        return (
            HashMap::new(),
            Some("no executable ELF segment for sampled offsets".into()),
        );
    }

    let input = hex_lines(&order);
    let argv = [
        OsStr::new("addr2line"),
        OsStr::new("-a"),
        OsStr::new("-f"),
        OsStr::new("-i"),
        OsStr::new("-C"),
    ];
    let mut argv: Vec<&OsStr> = argv.to_vec();
    argv.extend([OsStr::new("-e"), debug.as_os_str()]);
    let result = progress.run(Stage::Addr2line, || command(&argv, Some(&input)));

    if result.returncode != 0 {
        let stderr = result.stderr.trim();
        return (
            HashMap::new(),
            Some(if stderr.is_empty() {
                "addr2line failed".into()
            } else {
                stderr.to_owned()
            }),
        );
    }

    progress.run(Stage::InlineParse, || {
        let mut functions: HashMap<i128, Vec<String>> = HashMap::new();
        let mut lines = splitlines(&result.stdout).into_iter();
        let mut offset = None;

        while let Some(line) = lines.next() {
            if let Some(address) = crate::perf::parse_address(line) {
                offset = lookup.get(&address).copied();
            } else {
                lines.next(); // addr2line prints one source line after every function.

                if let (Some(offset), true) = (offset, line != "??") {
                    functions.entry(offset).or_default().push(line.to_owned());
                }
            }
        }

        (functions, None)
    })
}

/// Python `resolve_split`: replace physical frames where matching DWARF names the inline chain.
pub fn resolve_split(
    rows: &mut [Sample],
    debug_files: &HashMap<String, PathBuf>,
    problems: &mut Vec<String>,
    progress: &Scope<'_>,
) {
    let mut binaries: Vec<String> = Vec::new();
    let mut offsets: HashMap<String, HashSet<i128>> = HashMap::new();

    for row in rows.iter() {
        for frame in &row.leaf_first {
            if let (true, Some(offset)) = (debug_files.contains_key(&frame.dso), frame.offset) {
                if !offsets.contains_key(&frame.dso) {
                    binaries.push(frame.dso.clone());
                }

                offsets.entry(frame.dso.clone()).or_default().insert(offset);
            }
        }
    }

    let mut inlines: HashMap<String, HashMap<i128, Vec<String>>> = HashMap::new();

    for (index, binary) in binaries.into_iter().enumerate() {
        let (names, problem) = inline_names(
            Path::new(&binary),
            &debug_files[&binary],
            &offsets[&binary],
            &progress.item(index),
        );

        if let Some(problem) = problem {
            problems.push(format!("{binary}: {problem}"));
        }

        inlines.insert(binary, names);
    }

    progress.run(Stage::InlineApply, || {
        for row in rows.iter_mut() {
            let mut frames = Vec::with_capacity(row.leaf_first.len());

            for mut frame in std::mem::take(&mut row.leaf_first) {
                let offset = frame.offset.take();
                let names = offset.and_then(|offset| {
                    inlines.get(&frame.dso).and_then(|names| names.get(&offset))
                });

                match names {
                    Some(names) if !names.is_empty() => {
                        frames.extend(names.iter().enumerate().map(|(index, name)| Frame {
                            function: name.clone(),
                            inline: index < names.len() - 1,
                            ..frame.clone()
                        }))
                    }
                    _ => frames.push(frame),
                }
            }

            row.leaf_first = frames;
        }
    });
}

#[cfg(test)]
mod tests;
