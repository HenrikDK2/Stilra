//! Turn raw sampled addresses into functions and `file:line` with addr2line and split debug info
//!.

use crate::json::Value;
use crate::list;
use crate::perf::{
    checked_debug, command, debug_roots, elf_id, parse_address, splitlines, valid_module_path,
};
use crate::perf_symbols::{hex_lines, load_segments, virtual_address};
use crate::symbol_modules::{stand_in, verify};
use crate::tally::{Counter, Ordered};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

/// `(function, file, line)` as the tuple value the idle budget counts.
fn frame(function: &str, file: &str, line: i64) -> Value {
    list![function, file, line]
}

/// Python `symbolize`: file offsets of one module → `[(function, file, line)]`, innermost first.
fn symbolize(
    path: &str,
    offsets: &[i128],
    returns: &[i128],
    problems: &mut Vec<String>,
) -> HashMap<i128, Vec<Value>> {
    let recorded = Path::new(path);
    let module = if recorded.is_file() {
        recorded
    } else if let Some(stand_in) = stand_in(path) {
        // File offsets of the call sites (`returns` holds the address before the return).
        let after: Vec<i128> = returns.iter().map(|offset| offset + 1).collect();
        let sites = virtual_addresses(&stand_in, &after);

        match verify(&stand_in, &sites) {
            Ok(()) => {
                problems.push(format!(
                    "{path}: gone; symbolized with {} (call sites match)",
                    stand_in.display()
                ));
                return symbolize_file(&stand_in, offsets, problems);
            }
            Err(reason) => {
                problems.push(format!(
                    "{path}: stand-in {} rejected: {reason}",
                    stand_in.display()
                ));
                recorded
            }
        }
    } else {
        recorded
    };
    symbolize_file(module, offsets, problems)
}

fn virtual_addresses(binary: &Path, offsets: &[i128]) -> Vec<i128> {
    let segments = load_segments(binary);
    offsets
        .iter()
        .filter_map(|offset| virtual_address(&segments, *offset))
        .collect()
}

fn symbolize_file(
    module: &Path,
    offsets: &[i128],
    problems: &mut Vec<String>,
) -> HashMap<i128, Vec<Value>> {
    let path = module.to_string_lossy().into_owned();
    let path = path.as_str();

    if !valid_module_path(module) {
        problems.push(format!("mapped file invalid or gone: {path}"));
        return HashMap::new();
    }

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

    if !valid_module_path(&target) {
        problems.push(format!("symbol target invalid: {}", target.display()));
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

    let input = hex_lines(&order);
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

    let has_lines = names.values().flatten().any(|row| !row[1].s().is_empty());

    if debug.is_none() && !has_lines {
        let build_id = build_id.as_deref().unwrap_or("None");
        problems.push(format!(
            "{path}: no split debug info for build-id {build_id}; names only"
        ));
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
        maps.sort_unstable();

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
    let mut calls = HashSet::new();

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
            let address = if depth > 0 { address - 1 } else { address };
            wanted.add(Value::from(address), 1);

            if depth > 0 {
                calls.insert(address);
            }
        }
    }

    let mut grouped: Ordered<Ordered<i128>> = Ordered::new();
    let mut returns: HashMap<String, Vec<i128>> = HashMap::new();

    for (address, _) in wanted.most_common() {
        let address = address.as_i128().unwrap_or(0);

        if let Some((path, offset)) = module.locate(address)
            && !path.is_empty()
        {
            grouped
                .entry(path.into(), Ordered::new)
                .insert(Value::from(offset), address);

            if calls.contains(&address) {
                returns.entry(path.to_owned()).or_default().push(offset);
            }
        }
    }

    let mut table = HashMap::new();

    for (path, offsets) in grouped.iter() {
        let path = path.s();
        let keys: Vec<i128> = offsets
            .iter()
            .map(|(offset, _)| offset.as_i128().unwrap_or(0))
            .collect();
        let calls = returns.get(path).map_or(&[][..], Vec::as_slice);
        let mut names = symbolize(path, &keys, calls, problems);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbolize_file_rejects_untrusted_module_paths() {
        for bad in ["@/etc/passwd", "--help", "relative.so", "/tmp", "/dev/null"] {
            let mut problems = Vec::new();
            let result = symbolize_file(Path::new(bad), &[0x10], &mut problems);
            assert!(result.is_empty(), "{bad:?} must not resolve");
            assert!(
                problems.iter().any(|p| p.contains("invalid or gone")),
                "expected invalid-path problem for {bad:?}, got {problems:?}"
            );
        }
    }
}
