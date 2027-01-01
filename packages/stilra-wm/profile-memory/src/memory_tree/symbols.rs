//! Offline symbolization of sampled heap call chains.

use crate::addr2line::{Answers, Requests};
use crate::json::Value;
use crate::perf::{checked_debug, debug_roots, elf_id};
use crate::symbol_modules::{stand_in, verify, with_build_id};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// `(function, file:line)` frames for each runtime return address (hex text).
pub type Names = HashMap<String, Vec<(String, String)>>;

/// Frames that belong to the allocator machinery rather than to the code that allocated
///.
fn allocator_frame(function: &str) -> bool {
    const BRACKETED: [&str; 5] = [
        "stilra_sys::heap_profile",
        "stilra_sys_profiling::heap_profile",
        "alloc::",
        "core::",
        "hashbrown::",
    ];
    const PLAIN: [&str; 15] = [
        "__rustc::",
        "__rust_",
        "__rg_",
        "__rdl_",
        "__libc_",
        "_int_",
        "malloc",
        "calloc",
        "realloc",
        "posix_memalign",
        "aligned_alloc",
        "operator new",
        "je_",
        "tcache",
        "sysmalloc",
    ];
    let unbracketed = function.strip_prefix('<').unwrap_or(function);

    BRACKETED
        .iter()
        .any(|prefix| unbracketed.starts_with(prefix))
        || PLAIN.iter().any(|prefix| function.starts_with(prefix))
}

/// `RUNTIME_PATH`: `(^|/)(rustc/|library/(alloc|core|std)/)`.
fn runtime_path(location: &str) -> bool {
    ["rustc/", "library/alloc/", "library/core/", "library/std/"]
        .iter()
        .any(|part| location.starts_with(part) || location.contains(&format!("/{part}")))
}

/// The first frame outside allocator and language-runtime internals.
pub(super) fn primary(frames: &[(String, String)]) -> (String, String) {
    frames
        .iter()
        .find(|(function, location)| !allocator_frame(function) && !runtime_path(location))
        .cloned()
        .unwrap_or_else(|| ("?".into(), "?".into()))
}

pub(super) fn chain(frames: &[(String, String)], limit: usize) -> Vec<String> {
    frames
        .iter()
        .filter(|(function, _)| !allocator_frame(function))
        .take(limit)
        .map(|(function, location)| format!("{function} ({location})"))
        .collect()
}

fn hex(text: &str) -> Option<i128> {
    let digits = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    i128::from_str_radix(&digits.replace('_', ""), 16).ok()
}

/// Separate debug info by build id (Nix `debug` output, /usr/lib/debug), else the module.
fn debug_file(module: PathBuf) -> PathBuf {
    elf_id(&module)
        .and_then(|build_id| checked_debug(&build_id, &debug_roots(&["STILRA_DEBUG_DIRS"])).0)
        .unwrap_or(module)
}

/// The last component of `path`.
fn file_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// The mapped file, or its verified stand-in from `STILRA_SYMBOL_MODULES` when it is gone.
///
/// With the `recorded` build id of the capture, the binary carrying that id wins: the mapped
/// file when it still matches, else a listed one that does.
fn module_file(path: &str, recorded: Option<&str>, offsets: &[i128]) -> Option<PathBuf> {
    if let Some(recorded) = recorded {
        let mapped = Path::new(path);

        if mapped.is_file() && elf_id(mapped).as_deref() == Some(recorded) {
            return Some(path.into());
        }

        return with_build_id(path, recorded);
    }

    if Path::new(path).is_file() {
        return Some(path.into());
    }

    let Some(stand_in) = stand_in(path) else {
        return Some(path.into());
    };
    // Offsets are call sites; their return addresses are one past.
    let returns: Vec<i128> = offsets.iter().map(|offset| offset + 1).collect();

    match verify(&stand_in, &returns) {
        Ok(()) => Some(stand_in),
        Err(_) => None,
    }
}

/// The runtime return addresses of sampled heap sites, waiting for their names.
#[derive(Default)]
pub struct Located {
    /// `module+offset` for every address, kept where nothing better is found.
    fallback: Names,
    modules: Vec<(PathBuf, Vec<(String, i128)>)>,
}

/// Find the modules of runtime return `addresses` and request their names; best effort.
pub fn locate(addresses: &[String], modules: &Value, requests: &mut Requests) -> Located {
    let mut identities: HashMap<String, String> = HashMap::new();
    let mut bases: Vec<(i128, i128, String)> = modules
        .items()
        .iter()
        .map(|row| {
            if !row["build_id"].s().is_empty() {
                identities.insert(row["path"].s().to_owned(), row["build_id"].s().to_owned());
            }

            (
                hex(row["base"].s()).unwrap_or(0),
                hex(row["end"].s()).unwrap_or(0),
                row["path"].s().to_owned(),
            )
        })
        .collect();
    bases.sort_unstable();
    let mut by_module: Vec<(String, Vec<(String, i128)>)> = Vec::new();
    let mut names = Names::new();
    let unknown = || vec![("?".to_owned(), "?".to_owned())];

    for text in addresses {
        let address = hex(text).unwrap_or(0);
        let index = bases.partition_point(|row| row.0 <= address);

        let Some((base, _, path)) = index
            .checked_sub(1)
            .map(|index| &bases[index])
            .filter(|row| address < row.1)
        else {
            names.insert(text.clone(), unknown());
            continue;
        };

        // A return address points after the call; look up the call itself.
        let offset = address - base - 1;

        match by_module.iter_mut().find(|(name, _)| name == path) {
            Some((_, rows)) => rows.push((text.clone(), offset)),
            None => by_module.push((path.clone(), vec![(text.clone(), offset)])),
        }

        names.insert(
            text.clone(),
            vec![(
                format!("{}+{:#x}", file_name(path), address - base),
                "?".into(),
            )],
        );
    }

    let modules = by_module
        .into_iter()
        .filter_map(|(path, rows)| {
            let offsets: Vec<i128> = rows.iter().map(|(_, offset)| *offset).collect();
            let recorded = identities.get(&path).map(String::as_str);
            let binary = debug_file(module_file(&path, recorded, &offsets)?);
            requests.add(&binary, offsets.into_iter().filter(|offset| *offset >= 0));
            Some((binary, rows))
        })
        .collect();

    Located {
        fallback: names,
        modules,
    }
}

impl Located {
    /// `[(function, file:line), ...]` for every located address.
    pub fn resolve(self, answers: &Answers) -> Names {
        let mut names = self.fallback;

        for (binary, rows) in self.modules {
            let Some(Ok(chains)) = answers.of(&binary) else {
                continue;
            };

            for (text, offset) in rows {
                if let Some(chain) = chains.get(&offset) {
                    let frames = chain
                        .iter()
                        .map(|frame| (frame.function.clone(), frame.place.clone()));
                    names.insert(text, frames.collect());
                }
            }
        }

        names
    }
}

#[test]
fn sampled_allocator_frames_do_not_hide_the_client_owner() {
    let frames = [
        ("stilra_sys_profiling::heap_profile::sample".into(), "?".into()),
        ("<stilra_sys_profiling::heap_profile::SamplingAllocator as core::alloc::global::GlobalAlloc>::realloc".into(), "?".into()),
        ("<files_core::entry::Entries>::push".into(), "?".into()),
    ];
    assert_eq!(primary(&frames), frames[2]);
    assert_eq!(primary(&frames[..2]).0, "?");
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn mismatched_module_retains_offset() {
    let exe = std::env::current_exe().unwrap();
    let modules = crate::list![
        crate::obj! {"path"=>exe.display().to_string(),"build_id"=>"deadbeef","base"=>"100","end"=>"200"}
    ];
    let located = locate(&["110".into()], &modules, &mut Requests::default());
    assert!(located.modules.is_empty());
    assert!(located.fallback["110"][0].0.ends_with("+0x10"));
}
