//! Which files without the execute bit pinning may make executable: programs only.

use std::{fs::File, os::unix::fs::FileExt, path::Path};

const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const PT_INTERP: u32 = 3;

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
        ET_DYN => count == header.len() && has_interpreter(file, &header, big),
        _ => false,
    }
}

fn has_interpreter(file: &File, header: &[u8; 64], big: bool) -> bool {
    let (offset, size, count) = if header[4] == 2 {
        (&header[32..40], &header[54..56], &header[56..58])
    } else {
        (&header[28..32], &header[42..44], &header[44..46])
    };

    let (offset, size) = (number(offset, big), number(size, big));

    (0..number(count, big)).any(|index| {
        let mut kind = [0; 4];
        let at = offset.checked_add(index * size);

        at.is_some_and(|at| file.read_exact_at(&mut kind, at).is_ok())
            && number(&kind, big) as u32 == PT_INTERP
    })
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
