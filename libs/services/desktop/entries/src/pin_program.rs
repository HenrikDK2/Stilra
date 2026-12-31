//! Which files without the execute bit pinning may make executable: programs only.

use std::{fs::File, os::unix::fs::FileExt, path::Path};

const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const DT_SONAME: u64 = 14;
const MAX_DYNAMIC: u64 = 4096;

/// A script with `#!`, an AppImage, or an ELF program: linked at a fixed address,
/// or position independent with an interpreter. Never a shared library or object.
pub(crate) fn is_program(path: &Path, file: &File) -> bool {
    let mut header = [0; 64];
    let count = file.read_at(&mut header, 0).unwrap_or(0);

    if header.starts_with(b"#!") {
        return true;
    }

    if count < 20 || !header.starts_with(b"\x7fELF") {
        return false;
    }

    if matches!(&header[8..11], b"AI\x01" | b"AI\x02") {
        return true;
    }

    // Some libraries, such as the C library, name an interpreter too.
    let library = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_none_or(|name| name.ends_with(".so") || name.contains(".so."));

    if library {
        return false;
    }

    let big = header[5] == 2;

    match number(&header[16..18], big) as u16 {
        ET_EXEC => true,
        ET_DYN => count == header.len() && is_position_independent_program(file, &header, big),
        _ => false,
    }
}

/// An interpreter and no shared object name: libraries such as the C library have
/// both.
fn is_position_independent_program(file: &File, header: &[u8; 64], big: bool) -> bool {
    let wide = header[4] == 2;
    let (offset, size, count) = if wide {
        (&header[32..40], &header[54..56], &header[56..58])
    } else {
        (&header[28..32], &header[42..44], &header[44..46])
    };

    let (offset, size) = (number(offset, big), number(size, big));
    let read = |at: Option<u64>, width: usize| {
        let mut bytes = [0; 8];
        let field = &mut bytes[..width];
        file.read_exact_at(field, at?).ok()?;
        Some(number(field, big))
    };
    let word = if wide { 8 } else { 4 };
    let mut interpreter = false;

    for index in 0..number(count, big) {
        let Some(at) = offset.checked_add(index * size) else {
            return false;
        };

        match read(Some(at), 4).map(|kind| kind as u32) {
            Some(PT_INTERP) => interpreter = true,
            Some(PT_DYNAMIC) => {
                let start = read(at.checked_add(if wide { 8 } else { 4 }), word);
                let length = read(at.checked_add(if wide { 32 } else { 16 }), word);
                let (Some(start), Some(length)) = (start, length) else {
                    return false;
                };

                let entry = 2 * word as u64;

                for tag in 0..(length / entry).min(MAX_DYNAMIC) {
                    match read(start.checked_add(tag * entry), word) {
                        Some(DT_SONAME) => return false,
                        Some(0) | None => break,
                        Some(_) => {}
                    }
                }
            }
            Some(_) => {}
            None => return false,
        }
    }

    interpreter
}

fn number(bytes: &[u8], big: bool) -> u64 {
    let add = |value: u64, byte: &u8| value << 8 | u64::from(*byte);

    if big {
        bytes.iter().fold(0, add)
    } else {
        bytes.iter().rev().fold(0, add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_programs_qualify() {
        let dir = std::env::temp_dir().join(format!("pin-program-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let check = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            fs::write(&path, bytes).unwrap();
            is_program(&path, &File::open(&path).unwrap())
        };
        // This test binary is a position independent program with an interpreter.
        let program = fs::read(std::env::current_exe().unwrap()).unwrap();

        assert!(check("tool", &program));
        assert!(check("run", b"#!/bin/sh\n"));
        assert!(!check("libtool.so", &program));
        assert!(!check("libtool.so.6", &program));
        assert!(!check("notes", b"plain text"));

        // The C library names an interpreter too, under any file name.
        let maps = fs::read_to_string("/proc/self/maps").unwrap();
        let libc = maps
            .split_whitespace()
            .find(|word| word.starts_with('/') && word.contains("/libc.so"))
            .expect("the test binary loads the C library");
        assert!(!check("helper", &fs::read(libc).unwrap()));

        let mut other = program;
        other[16] = 1; // A relocatable object.
        assert!(!check("tool.o", &other));

        // Position independent without an interpreter: a library under any name.
        let mut library = vec![0; 120];
        library[..8].copy_from_slice(b"\x7fELF\x02\x01\x01\x00");
        library[16] = 3;
        library[32] = 64;
        library[54] = 56;
        library[56] = 1;
        library[64] = 1;
        assert!(!check("plugin", &library));
        library[16] = 2;
        assert!(check("static", &library));
        fs::remove_dir_all(dir).unwrap();
    }
}
