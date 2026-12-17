use super::{Kind, members};

fn header(name: &[u8], kind: u8, size: usize, prefix: &[u8]) -> Vec<u8> {
    let mut block = vec![0u8; 512];
    block[..name.len()].copy_from_slice(name);
    block[100..107].copy_from_slice(b"0000644");
    block[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    block[156] = kind;
    block[257..263].copy_from_slice(b"ustar\0");
    block[263..265].copy_from_slice(b"00");
    block[345..345 + prefix.len()].copy_from_slice(prefix);
    block[148..156].copy_from_slice(b"        ");
    let sum: usize = block.iter().map(|byte| usize::from(*byte)).sum();
    block[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    block
}

fn entry(archive: &mut Vec<u8>, name: &[u8], kind: u8, data: &[u8], prefix: &[u8]) {
    archive.extend(header(name, kind, data.len(), prefix));
    archive.extend_from_slice(data);
    archive.resize(archive.len().div_ceil(512) * 512, 0);
}

fn finish(mut archive: Vec<u8>) -> Vec<u8> {
    archive.extend([0u8; 1024]);
    archive
}

#[test]
fn reads_files_directories_prefixes_and_long_names() {
    let mut archive = Vec::new();
    entry(&mut archive, b"pkg/", b'5', b"", b"");
    entry(&mut archive, b"a.rs", b'0', b"fn main() {}\n", b"pkg/src");
    let long = [b"pkg/".to_vec(), vec![b'n'; 150]].concat();
    entry(
        &mut archive,
        b"././@LongLink",
        b'L',
        &[&long[..], b"\0"].concat(),
        b"",
    );
    entry(&mut archive, b"short", 0, b"x", b"");
    entry(&mut archive, b"pkg/link", b'2', b"", b"");
    let archive = finish(archive);
    let found = members(&archive).unwrap_or_else(|why| panic!("{why}"));
    let names: Vec<&[u8]> = found.iter().map(|member| &member.name[..]).collect();
    assert_eq!(names, [&b"pkg"[..], b"pkg/src/a.rs", &long, b"pkg/link"]);
    assert!(matches!(found[0].kind, Kind::Directory));
    assert!(matches!(found[1].kind, Kind::File) && found[1].data == b"fn main() {}\n");
    assert!(matches!(found[2].kind, Kind::File) && found[2].data == b"x");
    assert!(matches!(found[3].kind, Kind::Other));
}

#[test]
fn malformed_archives_are_rejected() {
    let mut good = Vec::new();
    entry(&mut good, b"pkg/a", b'0', b"data", b"");
    let good = finish(good);
    assert!(members(&good).is_ok());
    let mut checksum = good.clone();
    checksum[0] = b'q';
    assert!(members(&checksum).is_err());
    let mut trailing = good.clone();
    trailing.push(1);
    assert!(members(&trailing).is_err());
    assert!(members(&good[..600]).is_err());
    let mut size = good;
    size[124..135].copy_from_slice(b"00000000x04");
    assert!(members(&size).is_err());
    let mut directory = Vec::new();
    entry(&mut directory, b"pkg/", b'5', b"data", b"");
    assert!(members(&finish(directory)).is_err());
}
