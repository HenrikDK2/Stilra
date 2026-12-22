//! Turn raw sampled addresses into functions and `file:line` with addr2line and split debug info
//!.

use crate::addr2line::{Answers, Frame, Requests};
use crate::json::Value;
use crate::list;
use crate::perf::{checked_debug, debug_roots, elf_id, valid_module_path};
use crate::perf_symbols::{load_segments, virtual_address};
use crate::symbol_modules::{stand_in, verify};
use crate::tally::{Counter, Ordered};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// `(function, file, line)` as the tuple value the idle budget counts.
fn frame(function: &str, file: &str, line: i64) -> Value {
    list![function, file, line]
}

fn row(Frame { function, place }: &Frame) -> Value {
    let (file, number) = place.rsplit_once(':').unwrap_or(("", place));
    let number = number.split_whitespace().next().unwrap_or("0");

    let number = if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) {
        number.parse().unwrap_or(0)
    } else {
        0
    };

    frame(function, if file == "??" { "" } else { file }, number)
}

/// The sampled addresses of one mapped module.
struct Sampled {
    /// Mapped path as recorded.
    path: String,
    /// `(file offset, runtime address)` of every sampled address, most frequent first.
    addresses: Vec<(i128, i128)>,
    lookup: Option<Lookup>,
}

/// Where addr2line finds the names of a module.
struct Lookup {
    binary: PathBuf,
    /// Set without split debug info: the build id to name in the report.
    without_debug: Option<String>,
    virtual_addresses: HashMap<i128, i128>,
}

/// The binary to read for a mapped `path`: itself, or a checked stand-in once it is gone.
/// `returns` are the file offsets of the addresses before a return.
fn module(path: &str, returns: &[i128], problems: &mut Vec<String>) -> PathBuf {
    let recorded = PathBuf::from(path);

    if recorded.is_file() {
        return recorded;
    }

    let Some(stand_in) = stand_in(path) else {
        return recorded;
    };
    let segments = load_segments(&stand_in);
    let sites: Vec<i128> = returns
        .iter()
        .filter_map(|offset| virtual_address(&segments, offset + 1))
        .collect();

    match verify(&stand_in, &sites) {
        Ok(()) => {
            problems.push(format!(
                "{path}: gone; symbolized with {} (call sites match)",
                stand_in.display()
            ));
            stand_in
        }
        Err(reason) => {
            problems.push(format!(
                "{path}: stand-in {} rejected: {reason}",
                stand_in.display()
            ));
            recorded
        }
    }
}

impl Lookup {
    fn new(module: &Path, offsets: &[(i128, i128)], problems: &mut Vec<String>) -> Option<Self> {
        if !valid_module_path(module) {
            problems.push(format!(
                "mapped file invalid or gone: {}",
                module.to_string_lossy()
            ));
            return None;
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

        if let Some(target) = debug.as_ref().filter(|target| !valid_module_path(target)) {
            problems.push(format!("symbol target invalid: {}", target.display()));
            return None;
        }

        let segments = load_segments(module);
        let virtual_addresses: HashMap<i128, i128> = offsets
            .iter()
            .filter_map(|(offset, _)| Some((*offset, virtual_address(&segments, *offset)?)))
            .collect();

        (!virtual_addresses.is_empty()).then(|| Self {
            without_debug: debug
                .is_none()
                .then(|| build_id.unwrap_or_else(|| "None".into())),
            binary: debug.unwrap_or_else(|| module.to_path_buf()),
            virtual_addresses,
        })
    }

    /// `[(function, file, line)]` by file offset, innermost first.
    fn names(
        &self,
        path: &str,
        answers: &Answers,
        problems: &mut Vec<String>,
    ) -> HashMap<i128, Vec<Value>> {
        let chains = match answers.of(&self.binary) {
            Some(Ok(chains)) => chains,
            Some(Err(failure)) => {
                problems.push(format!("{path}: {failure}"));
                return HashMap::new();
            }
            None => return HashMap::new(),
        };
        let names: HashMap<i128, Vec<Value>> = self
            .virtual_addresses
            .iter()
            .filter_map(|(offset, address)| {
                Some((*offset, chains.get(address)?.iter().map(row).collect()))
            })
            .collect();
        let has_lines = names.values().flatten().any(|row| !row[1].s().is_empty());

        if let (Some(build_id), false) = (&self.without_debug, has_lines) {
            problems.push(format!(
                "{path}: no split debug info for build-id {build_id}; names only"
            ));
        }

        names
    }
}

/// Python `Module.locate`: `(path, file offset)` of a sampled address.
struct Maps {
    maps: Vec<(i128, i128, i128, String)>,
}

impl Maps {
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

/// The sampled stacks of one process, sorted by module and waiting for their names.
pub struct Stacks {
    modules: Vec<Sampled>,
    problems: Vec<String>,
}

impl Stacks {
    /// Find the modules of the sampled addresses in `data` and request their names.
    pub fn locate(data: &Value, requests: &mut Requests) -> Self {
        let maps = Maps::new(&data["maps"]);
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

        let mut grouped: Ordered<Vec<(i128, i128)>> = Ordered::new();

        for (address, _) in wanted.most_common() {
            let address = address.as_i128().unwrap_or(0);

            if let Some((path, offset)) = maps.locate(address)
                && !path.is_empty()
            {
                grouped.entry(path.into(), Vec::new).push((offset, address));
            }
        }

        let mut problems = Vec::new();
        let modules = grouped
            .iter()
            .map(|(path, addresses)| {
                let path = path.s();
                let returns: Vec<i128> = addresses
                    .iter()
                    .filter(|(_, address)| calls.contains(address))
                    .map(|(offset, _)| *offset)
                    .collect();
                let module = module(path, &returns, &mut problems);
                let lookup = Lookup::new(&module, addresses, &mut problems);

                if let Some(lookup) = &lookup {
                    requests.add(&lookup.binary, lookup.virtual_addresses.values().copied());
                }

                Sampled {
                    path: path.to_owned(),
                    addresses: addresses.clone(),
                    lookup,
                }
            })
            .collect();

        Self { modules, problems }
    }

    /// `{address: [(function, file, line)]}` of the sampled addresses.
    pub fn resolve(
        &self,
        answers: &Answers,
        problems: &mut Vec<String>,
    ) -> HashMap<i128, Vec<Value>> {
        problems.extend_from_slice(&self.problems);
        let mut table = HashMap::new();

        for module in &self.modules {
            let names = module
                .lookup
                .as_ref()
                .map(|lookup| lookup.names(&module.path, answers, problems))
                .unwrap_or_default();
            let name = Path::new(&module.path)
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());

            for (offset, address) in &module.addresses {
                let resolved = names
                    .get(offset)
                    .cloned()
                    .unwrap_or_else(|| vec![frame(&format!("{name}+{offset:#x}"), "", 0)]);
                table.insert(*address, resolved);
            }
        }

        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_module_paths_are_not_looked_up() {
        for bad in ["@/etc/passwd", "--help", "relative.so", "/tmp", "/dev/null"] {
            let mut problems = Vec::new();
            let lookup = Lookup::new(Path::new(bad), &[(0x10, 0x10)], &mut problems);
            assert!(lookup.is_none(), "{bad:?} must not resolve");
            assert!(
                problems.iter().any(|p| p.contains("invalid or gone")),
                "expected invalid-path problem for {bad:?}, got {problems:?}"
            );
        }
    }
}
