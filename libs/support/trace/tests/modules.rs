//! Public module and build ID exports with a synthetic ELF binary.
use stilra_trace::profile::{Mapping, elf_build_id, write_build_ids, write_modules};
const PT_NOTE: u32 = 4;
const NT_GNU_BUILD_ID: u32 = 3;
fn elf_with_build_id(id: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0_u8; 64];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[0x20..0x28].copy_from_slice(&64_u64.to_le_bytes());
    bytes[0x36..0x38].copy_from_slice(&56_u16.to_le_bytes());
    bytes[0x38..0x3a].copy_from_slice(&1_u16.to_le_bytes());
    let mut notes = Vec::new();
    notes.extend(4_u32.to_le_bytes());
    notes.extend((id.len() as u32).to_le_bytes());
    notes.extend(NT_GNU_BUILD_ID.to_le_bytes());
    notes.extend(b"GNU\0");
    notes.extend(id);
    let mut header = vec![0_u8; 56];
    header[..4].copy_from_slice(&PT_NOTE.to_le_bytes());
    header[8..16].copy_from_slice(&120_u64.to_le_bytes());
    header[32..40].copy_from_slice(&(notes.len() as u64).to_le_bytes());
    bytes.extend(header);
    bytes.extend(notes);
    bytes
}

#[test]
fn modules_record_the_build_id_and_executable_base_of_each_binary() {
    let dir = std::env::temp_dir().join(format!("stilra-modules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let binary = dir.join("stilra-wm");
    std::fs::write(&binary, elf_with_build_id(&[0xde, 0xad, 0xbe, 0xef])).unwrap();
    assert_eq!(elf_build_id(&binary).as_deref(), Some("deadbeef"));
    std::fs::write(dir.join("plain"), b"not an elf at all").unwrap();
    assert_eq!(elf_build_id(&dir.join("plain")), None);

    let path = binary.to_str().unwrap();
    let map = |start, end, offset, executable| Mapping {
        start,
        end,
        offset,
        executable,
        path,
    };
    let mut out = Vec::new();
    let rows = [
        map(0x1000, 0x2000, 0, false),
        map(0x2000, 0x5000, 0x1000, true),
        map(0x9000, 0xa000, 0, true),
    ];
    write_modules(&mut out, rows.into_iter()).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains(r#""base":"0x1000","end":"0x5000","exec_base":"0x2000""#));
    assert!(text.contains(r#""build_id":"deadbeef""#));

    assert!(text.contains(r#""base":"0x9000","end":"0xa000""#));
    let mut ids = Vec::new();
    write_build_ids(&mut ids, [path, path].into_iter()).unwrap();
    assert!(String::from_utf8(ids).unwrap().ends_with(r#":"deadbeef""#));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn process_maps_preserve_executable_offsets_paths_and_missing_ids() {
    let maps = concat!(
        "1000-2000 r--p 0000 00:01 1 /gone file (deleted)\n",
        "2000-3000 r-xp 1000 00:01 1 /gone file (deleted)\n",
        "malformed\n",
        "4000-5000 r-xp 0000 00:00 0 [vdso]\n",
    );
    let mut output = Vec::new();
    let rows = stilra_trace_resources::modules::mappings(maps);
    write_modules(&mut output, rows).unwrap();
    assert_eq!(
        output,
        br#"{"path":"/gone file (deleted)","base":"0x1000","end":"0x3000","exec_base":"0x2000"}"#
    );
    let mut ids = Vec::new();
    let executable = stilra_trace_resources::modules::mappings(maps)
        .filter(|mapping| mapping.executable && mapping.path.starts_with('/'))
        .map(|mapping| mapping.path);
    write_build_ids(&mut ids, executable).unwrap();
    assert!(ids.is_empty());
}
