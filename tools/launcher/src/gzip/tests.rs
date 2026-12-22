use super::{crc32, gunzip};
use crate::inflate::inflate;
use std::io::Write;
use std::process::{Command, Stdio};

/// Compress with the system `gzip`, so fixed and dynamic blocks come from a real encoder.
fn gzip(data: &[u8], level: &str) -> Vec<u8> {
    let mut child = Command::new("gzip")
        .args(["-c", "-n", level])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("gzip: {error}"));
    let mut input = child.stdin.take().unwrap_or_else(|| panic!("gzip stdin"));
    let data = data.to_vec();
    let writer = std::thread::spawn(move || input.write_all(&data));
    let output = child
        .wait_with_output()
        .unwrap_or_else(|error| panic!("gzip: {error}"));
    assert!(writer.join().is_ok_and(|result| result.is_ok()));
    output.stdout
}

fn sample() -> Vec<u8> {
    let mut data = Vec::new();
    let mut seed = 7u32;
    for index in 0..200_000u32 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let byte = if index % 3 == 0 {
            (seed >> 24) as u8
        } else {
            b"launcher"[(index % 8) as usize]
        };
        data.push(byte);
    }
    data
}

#[test]
fn crc_matches_reference() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn stored_and_fixed_blocks() {
    // A final stored block holding "abc", then a fixed block for "a".
    assert_eq!(
        inflate(&[1, 3, 0, 0xFC, 0xFF, b'a', b'b', b'c'], 10),
        Ok((b"abc".to_vec(), 8))
    );
    assert_eq!(inflate(&[0x4B, 0x04, 0x00], 10), Ok((b"a".to_vec(), 3)));
    assert!(inflate(&[1, 3, 0, 0xFC, 0xFE, b'a', b'b', b'c'], 10).is_err());
    assert!(inflate(&[0x07], 10).is_err());
}

#[test]
fn gzip_round_trips_every_level() {
    let data = sample();
    for level in ["-1", "-6", "-9"] {
        assert_eq!(
            gunzip(&gzip(&data, level)).as_deref(),
            Ok(&data[..]),
            "{level}"
        );
    }
    let mut members = gzip(b"one ", "-6");
    members.extend(gzip(b"two", "-1"));
    assert_eq!(gunzip(&members).as_deref(), Ok(&b"one two"[..]));
    assert_eq!(gunzip(&gzip(b"", "-6")).as_deref(), Ok(&b""[..]));
}

#[test]
fn damaged_gzip_is_rejected() {
    let good = gzip(&sample(), "-6");
    let mut crc = good.clone();
    let at = crc.len() - 6;
    crc[at] ^= 1;
    assert!(gunzip(&crc).is_err());
    let mut body = good.clone();
    body[good.len() / 2] ^= 0x40;
    assert!(gunzip(&body).is_err());
    assert!(gunzip(&good[..good.len() - 1]).is_err());
    let mut trailing = good.clone();
    trailing.push(b'x');
    assert!(gunzip(&trailing).is_err());
    assert!(gunzip(b"").is_err());
    assert!(inflate(&good[10..], 1000).is_err(), "output limit");
}

#[test]
fn registry_archive_unpacks_when_present() {
    let home = std::env::var_os("CARGO_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".cargo"))
        });
    let Some(cache) = home.map(|home| home.join("registry/cache")) else {
        return;
    };
    for entry in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        let Ok(bytes) = std::fs::read(entry.path().join("regex-lite-0.1.9.crate")) else {
            continue;
        };
        let tarball = gunzip(&bytes).unwrap_or_else(|why| panic!("{why}"));
        let members = crate::tar::members(&tarball).unwrap_or_else(|why| panic!("{why}"));
        assert!(
            members
                .iter()
                .any(|member| member.name == b"regex-lite-0.1.9/Cargo.toml")
        );
        assert!(
            members
                .iter()
                .all(|member| member.name.starts_with(b"regex-lite-0.1.9/"))
        );
    }
}
