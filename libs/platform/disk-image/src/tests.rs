
use super::*;

#[test]
fn expansion_past_the_limit_fails() {
    let Some(program) = XZ.get_or_init(xz).clone() else {
        return;
    };

    let path = std::env::temp_dir().join(format!("stilra-bomb-{}.xz", std::process::id()));
    let mut compressor = Command::new(program)
        .args(["--compress", "--stdout"])
        .stdin(Stdio::piped())
        .stdout(File::create(&path).unwrap())
        .spawn()
        .unwrap();
    let mut input = compressor.stdin.take().unwrap();
    input.write_all(&vec![0; 4 << 20]).unwrap();
    drop(input);
    assert!(compressor.wait().unwrap().success());

    let cancel = Cancel::new().unwrap();
    let open = || File::open(&path).unwrap();
    assert!(expand(open(), &cancel, 8 << 20).is_ok());
    let error = expand(open(), &cancel, 1 << 20).unwrap_err();
    std::fs::remove_file(&path).unwrap();

    assert_eq!(error.to_string(), "The compressed image expands too far");
}

#[test]
fn scratch_limit_reserves_headroom_and_caps_at_available_space() {
    assert_eq!(scratch_limit(MAX_EXPANDED, 100 << 30), MAX_EXPANDED);
    assert_eq!(
        scratch_limit(MAX_EXPANDED, 4 << 30),
        (4 << 30) - SCRATCH_HEADROOM
    );
    assert_eq!(scratch_limit(MAX_EXPANDED, 100 << 20), 75 << 20);
    assert_eq!(scratch_limit(MAX_EXPANDED, 0), 0);
}

#[test]
fn first_mismatch_uses_the_absolute_offset_inside_a_chunk() {
    let offset = CHUNK as u64;
    let source = [0; 31];
    verify(&source, &source, offset).unwrap();
    for first in [0, 7, 30] {
        let mut readback = source;
        readback[first] = 1;
        readback[30] = 1;
        let err = verify(&source, &readback, offset).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("Verification mismatch at byte {}", CHUNK + first)
        );
    }
}
