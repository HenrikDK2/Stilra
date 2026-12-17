//! Stand-in binaries for mapped modules that are gone, such as a capture from another machine.
//!
//! `STILRA_SYMBOL_MODULES` lists directories (`:` separated). A mapped file that no longer
//! exists is replaced by the same-named file there, built from the commit the capture names.
//! A replacement is trusted only when the sampled return addresses sit right after call
//! instructions in its code: the text layout is then the recorded one, so offsets mean the
//! same functions. Otherwise its names would be plausible but unrelated.

use crate::perf_symbols::load_segments;
use std::path::{Path, PathBuf};

const VARIABLE: &str = "STILRA_SYMBOL_MODULES";
/// Distinct return addresses needed before a layout counts as checked.
const MIN_CHECKED: usize = 20;
/// Share of return addresses that must follow a call (the rest may be tail-call artifacts).
const MIN_AGREEING: f64 = 0.98;

/// The same-named file of a missing mapped `path` in a listed directory.
pub fn stand_in(path: &str) -> Option<PathBuf> {
    find(&std::env::var(VARIABLE).unwrap_or_default(), path)
}

fn find(directories: &str, path: &str) -> Option<PathBuf> {
    let name = Path::new(path).file_name()?;
    directories
        .split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| candidate.is_file())
}

/// Whether `at` (a file offset just past a call) follows a x86-64 call instruction.
fn follows_call(code: &[u8], at: usize) -> bool {
    let back = |count: usize| {
        at.checked_sub(count)
            .and_then(|index| code.get(index))
            .copied()
    };
    let register = |count: usize| matches!(back(count), Some(0xd0..=0xd7));
    let rex = |count: usize| matches!(back(count), Some(0x40..=0x4f));
    back(5) == Some(0xe8)
        || (back(6) == Some(0xff) && back(5) == Some(0x15))
        || (back(2) == Some(0xff) && register(1))
        || (rex(3) && back(2) == Some(0xff) && register(1))
        || (back(2) == Some(0xff) && matches!(back(1), Some(0x10..=0x17)))
        || (back(3) == Some(0xff) && matches!(back(2), Some(0x50..=0x57)))
        || (rex(4) && back(3) == Some(0xff) && matches!(back(2), Some(0x50..=0x57)))
        || (back(4) == Some(0xff) && back(3) == Some(0x54))
        || (back(6) == Some(0xff) && matches!(back(5), Some(0x90..=0x97)))
        || (rex(7) && back(6) == Some(0xff) && matches!(back(5), Some(0x90..=0x97)))
}

/// Why a stand-in binary was not trusted.
#[derive(Debug)]
pub struct Rejected(String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `Ok` when the return addresses (virtual addresses just past a call) of the sampled stacks
/// fit the code of `binary`; the reason otherwise.
pub fn verify(binary: &Path, returns: &[i128]) -> Result<(), Rejected> {
    let code =
        std::fs::read(binary).map_err(|error| Rejected(format!("unreadable: {error}")))?;
    let segments = load_segments(binary);
    let mut checked = 0_usize;
    let mut agreeing = 0_usize;

    for address in returns {
        let found = segments.iter().find_map(|(offset, (end, base))| {
            let inside = *address >= *base && address - base < end - offset;
            inside.then(|| offset + address - base)
        });

        if let Some(at) = found.and_then(|at| usize::try_from(at).ok()) {
            checked += 1;
            agreeing += usize::from(follows_call(&code, at));
        }
    }

    if checked < MIN_CHECKED {
        return Err(Rejected(format!(
            "only {checked} sampled return addresses fall in its code; layout unchecked"
        )));
    }

    if (agreeing as f64) < MIN_AGREEING * checked as f64 {
        return Err(Rejected(format!(
            "{agreeing} of {checked} sampled return addresses follow a call; layout differs"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_of_every_encoding_are_recognized_and_other_bytes_are_not() {
        let direct = [0xe8, 1, 2, 3, 4, 0x90];
        assert!(follows_call(&direct, 5));
        let through_register = [0x90, 0x90, 0x90, 0xff, 0xd0];
        assert!(follows_call(&through_register, 5));
        let rip_relative = [0xff, 0x15, 1, 2, 3, 4];
        assert!(follows_call(&rip_relative, 6));
        let plain = [0x90; 8];
        assert!(!follows_call(&plain, 6));
        assert!(!follows_call(&plain, 2));
    }

    #[test]
    fn the_stand_in_is_the_same_named_file_of_a_listed_directory() {
        let dir = std::env::temp_dir().join(format!("stilra-symbols-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".app-wrapped"), b"elf").unwrap();
        let listed = format!("/missing::{}", dir.display());
        let found = find(&listed, "/nix/store/x-app/bin/.app-wrapped");
        assert_eq!(found, Some(dir.join(".app-wrapped")));
        assert_eq!(find(&listed, "/nix/store/x-app/lib/other.so"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
