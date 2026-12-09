//! Probing a plain ELF must not scan it: one header read, nothing logged above Debug.

use std::{fs, io::Write};

use stilra_desktop::read_app_image_icon;

fn read_chars() -> u64 {
    fs::read_to_string("/proc/self/io")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("rchar: "))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn plain_elf_probe_reads_only_the_header() {
    let path = std::env::temp_dir().join(format!("plain-elf-{}", std::process::id()));
    let mut out = fs::File::create(&path).unwrap();
    out.write_all(b"\x7fELF\x02\x01\x01\x00\0\0\0\0\0\0\0\0")
        .unwrap();
    out.write_all(&vec![0; 40 << 20]).unwrap();
    drop(out);

    let file = fs::File::open(&path).unwrap();
    let before = read_chars();
    let icon = read_app_image_icon(&file, 1_000_000);
    let bytes = read_chars() - before;
    let _ = fs::remove_file(&path);

    assert!(icon.is_none());
    assert!(bytes <= 4096, "probe read {bytes} bytes of a plain ELF");
}
