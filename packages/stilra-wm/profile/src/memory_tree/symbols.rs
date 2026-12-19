//! Offline symbolization of sampled heap call chains.

use crate::json::Value;
use crate::symbol_modules::{stand_in, verify, with_build_id};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;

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

fn build_id(path: &str) -> Option<String> {
    crate::perf::elf_id(Path::new(path))
}

/// Separate debug info by build id (Nix `debug` output, /usr/lib/debug), else the module.
fn debug_file(path: &str) -> String {
    let Some(identifier) = build_id(path) else {
        return path.to_owned();
    };

    let mut roots: Vec<String> = Vec::new();

    for variable in ["STILRA_DEBUG_DIRS", "NIX_DEBUG_INFO_DIRS"] {
        let value = std::env::var(variable).unwrap_or_default();
        roots.extend(
            value
                .split(':')
                .filter(|root| !root.is_empty())
                .map(str::to_owned),
        );
    }

    roots.push("/usr/lib/debug".into());
    let (head, tail) = identifier.split_at(identifier.len().min(2));

    roots
        .iter()
        .map(|root| {
            Path::new(root)
                .join(".build-id")
                .join(head)
                .join(format!("{tail}.debug"))
        })
        .find(|candidate| crate::perf::valid_module_path(candidate))
        .map_or_else(
            || path.to_owned(),
            |candidate| candidate.to_string_lossy().into_owned(),
        )
}

/// Python `Path(path).name`.
fn file_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn addr2line(path: &str, offsets: &[i128]) -> Option<HashMap<i128, Vec<(String, String)>>> {
    let target = debug_file(path);

    if !crate::perf::valid_module_path(Path::new(&target)) {
        return None;
    }

    let valid: Vec<i128> = offsets
        .iter()
        .copied()
        .filter(|offset| *offset >= 0)
        .collect();

    if valid.is_empty() {
        return Some(HashMap::new());
    }

    let input = crate::perf_symbols::hex_lines(&valid);
    let result = crate::perf::command(
        &[
            OsStr::new("addr2line"),
            OsStr::new("-a"),
            OsStr::new("-f"),
            OsStr::new("-C"),
            OsStr::new("-i"),
            OsStr::new("-e"),
            OsStr::new(&target),
        ],
        Some(&input),
    );

    if result.returncode != 0 {
        return None;
    }

    let text = result.stdout;
    let mut resolved: HashMap<i128, Vec<(String, String)>> = HashMap::new();
    let mut current: Option<i128> = None;
    let mut pending: Option<String> = None;

    for line in text.lines() {
        let address = line.strip_prefix("0x").filter(|rest| {
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|char| matches!(char, '0'..='9' | 'a'..='f'))
        });

        if let Some(address) = address.and_then(|rest| i128::from_str_radix(rest, 16).ok()) {
            current = Some(address);
            resolved.insert(address, Vec::new());
            pending = None;
        } else if let Some(address) = current {
            match pending.take() {
                None => pending = Some(line.to_owned()),
                Some(function) => resolved
                    .entry(address)
                    .or_default()
                    .push((function, line.to_owned())),
            }
        }
    }

    Some(resolved)
}

/// The mapped file, or its verified stand-in from `STILRA_SYMBOL_MODULES` when it is gone.
///
/// With the `recorded` build id of the capture, the binary carrying that id wins: the mapped
/// file when it still matches, else a listed one that does.
fn module_file(path: &str, recorded: Option<&str>, offsets: &[i128]) -> String {
    if let Some(recorded) = recorded {
        let mapped = Path::new(path);

        if mapped.is_file() && crate::perf::elf_id(mapped).as_deref() == Some(recorded) {
            return path.to_owned();
        }

        if let Some(found) = with_build_id(path, recorded) {
            return found.to_string_lossy().into_owned();
        }
    }

    if Path::new(path).is_file() {
        return path.to_owned();
    }

    let Some(stand_in) = stand_in(path) else {
        return path.to_owned();
    };
    // Offsets are call sites; their return addresses are one past.
    let returns: Vec<i128> = offsets.iter().map(|offset| offset + 1).collect();

    match verify(&stand_in, &returns) {
        Ok(()) => stand_in.to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    }
}

/// Map runtime return addresses to `[(function, file:line), ...]`; offline, best effort.
pub fn symbolize(addresses: &[String], modules: &Value) -> Names {
    let mut identities: HashMap<String, String> = HashMap::new();
    let mut bases: Vec<(i128, i128, String)> = modules
        .items()
        .iter()
        .map(|row| {
            if row.has("build_id") {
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

    for (path, rows) in by_module {
        let offsets: Vec<i128> = rows.iter().map(|(_, offset)| *offset).collect();
        let Some(resolved) = addr2line(
            &module_file(&path, identities.get(&path).map(String::as_str), &offsets),
            &offsets,
        ) else {
            continue;
        };

        for (text, offset) in rows {
            let frames: Vec<(String, String)> = resolved
                .get(&offset)
                .into_iter()
                .flatten()
                .filter(|row| row.0 != "??")
                .cloned()
                .collect();

            if !frames.is_empty() {
                names.insert(text, frames);
            }
        }
    }

    names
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
fn rejects_untrusted_module_paths_for_binutils() {
    for bad in [
        "@/etc/passwd",
        "-n",
        "--help",
        "relative/libfoo.so",
        "/dev/null",
        "/tmp",
    ] {
        assert!(
            !crate::perf::valid_module_path(Path::new(bad)),
            "{bad:?} must be rejected"
        );
        assert!(build_id(bad).is_none(), "build_id accepted {bad:?}");
        assert!(
            addr2line(bad, &[0x10]).is_none(),
            "addr2line accepted {bad:?}"
        );
    }
}
