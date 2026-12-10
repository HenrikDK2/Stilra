//! Turn raw sampled addresses into functions and `file:line` with addr2line and split debug info
//! (idle_symbols.py).

use crate::json::Value;
use crate::list;
use crate::perf::{checked_debug, command, debug_roots, elf_id, parse_address, splitlines};
use crate::perf_symbols::{load_segments, virtual_address};
use crate::tally::{Counter, Ordered};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;

const MAX_ADDRESSES: usize = 150_000;

/// `(function, file, line)` as the tuple value the idle budget counts.
fn frame(function: &str, file: &str, line: i64) -> Value {
    list![function, file, line]
}

/// Python `symbolize`: file offsets of one module → `[(function, file, line)]`, innermost first.
fn symbolize(
    path: &str,
    offsets: &[i128],
    problems: &mut Vec<String>,
) -> HashMap<i128, Vec<Value>> {
    let module = Path::new(path);
    let build_id = elf_id(module);
    let mut debug = None;

    if let Some(build_id) = &build_id {
        let (found, rejected) = checked_debug(build_id, &debug_roots(&["STILRA_DEBUG_DIRS"]));
        problems.extend(
            rejected
                .iter()
                .map(|candidate| format!("mismatched split symbols: {candidate}")),
        );
        debug = found;
    }

    let target = debug.clone().unwrap_or_else(|| module.to_path_buf());

    if !module.is_file() {
        problems.push(format!("mapped file gone: {path}"));
        return HashMap::new();
    }

    let segments = load_segments(module);
    let mut by_vaddr: HashMap<i128, i128> = HashMap::new();
    let mut order = Vec::new();

    for offset in offsets {
        if let Some(vaddr) = virtual_address(&segments, *offset)
            && by_vaddr.insert(vaddr, *offset).is_none()
        {
            order.push(vaddr);
        }
    }

    if by_vaddr.is_empty() {
        return HashMap::new();
    }

    let input: String = order.iter().map(|vaddr| format!("{vaddr:x}\n")).collect();
    let argv = ["addr2line", "-a", "-f", "-i", "-C", "-e"].map(OsStr::new);
    let mut argv = argv.to_vec();
    argv.push(target.as_os_str());
    let result = command(&argv, Some(&input));

    if result.returncode != 0 {
        let stderr = result.stderr.trim();
        problems.push(format!(
            "{path}: {}",
            if stderr.is_empty() {
                "addr2line failed"
            } else {
                stderr
            }
        ));
        return HashMap::new();
    }

    if debug.is_none() {
        let build_id = build_id.as_deref().unwrap_or("None");
        problems.push(format!(
            "{path}: no split debug info for build-id {build_id}; names only"
        ));
    }

    let mut names: HashMap<i128, Vec<Value>> = HashMap::new();
    let mut lines = splitlines(&result.stdout).into_iter();
    let mut offset = None;

    while let Some(line) = lines.next() {
        if let Some(address) = parse_address(line) {
            offset = by_vaddr.get(&address).copied();
            continue;
        }

        let place = lines.next().unwrap_or("??:0");
        let (file, number) = place.rsplit_once(':').unwrap_or(("", place));
        let number = number.split_whitespace().next().unwrap_or("0");

        let number = if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) {
            number.parse().unwrap_or(0)
        } else {
            0
        };

        if let (Some(offset), true) = (offset, line != "??") {
            names.entry(offset).or_default().push(frame(
                line,
                if file == "??" { "" } else { file },
                number,
            ));
        }
    }

    names
}

/// Python `Module.locate`: `(path, file offset)` of a sampled address.
struct Module {
    maps: Vec<(i128, i128, i128, String)>,
}

impl Module {
    fn new(maps: &Value) -> Self {
        let mut maps: Vec<(i128, i128, i128, String)> = maps
            .items()
            .iter()
            .map(|row| {
                let number = |index: usize| row[index].as_i128().unwrap_or(0);
                (number(0), number(1), number(2), row[3].s().to_owned())
            })
            .collect();
        maps.sort();

        Self { maps }
    }

    fn locate(&self, address: i128) -> Option<(&str, i128)> {
        let index = self
            .maps
            .partition_point(|row| row.0 <= address)
            .checked_sub(1)?;
        let (start, end, offset, path) = &self.maps[index];

        (address < *end).then(|| (path.as_str(), address - start + offset))
    }
}

/// Python `resolve(data, problems)`: `{address: [(function, file, line)]}` for sampled stacks.
pub fn resolve(data: &Value, problems: &mut Vec<String>) -> HashMap<i128, Vec<Value>> {
    let module = Module::new(&data["maps"]);
    let stacks = data["stacks"].items();
    let mut wanted = Counter::new();

    for row in data["samples"].items() {
        let Some(stack) = row[2]
            .as_i64()
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| stacks.get(id))
        else {
            continue;
        };

        for (depth, address) in stack.items().iter().enumerate() {
            let address = address.as_i128().unwrap_or(0);
            wanted.add(
                Value::from(if depth > 0 { address - 1 } else { address }),
                1,
            );
        }
    }

    let mut grouped: Ordered<Ordered<i128>> = Ordered::new();

    for (address, _) in wanted.most_common().into_iter().take(MAX_ADDRESSES) {
        let address = address.as_i128().unwrap_or(0);

        if let Some((path, offset)) = module.locate(address)
            && !path.is_empty()
        {
            grouped
                .entry(path.into(), Ordered::new)
                .insert(Value::from(offset), address);
        }
    }

    let mut table = HashMap::new();

    for (path, offsets) in grouped.iter() {
        let path = path.s();
        let keys: Vec<i128> = offsets
            .iter()
            .map(|(offset, _)| offset.as_i128().unwrap_or(0))
            .collect();
        let mut names = symbolize(path, &keys, problems);
        let name = Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());

        for (offset, address) in keys.iter().zip(offsets.iter().map(|(_, address)| *address)) {
            let resolved = names
                .remove(offset)
                .unwrap_or_else(|| vec![frame(&format!("{name}+{offset:#x}"), "", 0)]);
            table.insert(address, resolved);
        }
    }

    table
}
