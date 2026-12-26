use super::*;

#[test]
fn growth_before_or_during_a_pass_rejects_the_image() {
    let cancel = Cancel::new().unwrap();
    let image = fs::scratch_file(&std::env::temp_dir()).unwrap();
    let target = fs::scratch_file(&std::env::temp_dir()).unwrap();
    image.write_all_at(b"original", 0).unwrap();
    for (before, verifying) in [(true, false), (false, false), (false, true)] {
        image.set_len(8).unwrap();
        target.set_len(0).unwrap();
        let opened = Image::from_file(image.try_clone().unwrap(), 0).unwrap();
        if before {
            image.write_all_at(b" growth", 8).unwrap();
        }

        let error = opened
            .write_and_verify(target.try_clone().unwrap(), &cancel, |progress| {
                if !before && progress.verifying == verifying && progress.bytes == progress.total {
                    image.write_all_at(b" growth", 8).unwrap();
                }
            })
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "The source image changed after it was opened"
        );
        if before {
            assert_eq!(target.metadata().unwrap().len(), 0);
        }
    }
}

#[test]
fn scratch_falls_back_when_the_first_directory_is_full_or_unknown() {
    let available = [Ok(0), Err(io::Error::other("space query failed")), Ok(32)];
    let candidates = available
        .into_iter()
        .map(|space| space.map(|bytes| (bytes, bytes)));
    assert_eq!(choose_scratch(64, candidates).unwrap(), (32, 24));

    let candidates = [Ok(("small", 8)), Ok(("large", 64)), Ok(("unneeded", 128))];
    assert_eq!(choose_scratch(32, candidates).unwrap(), ("large", 32));
    let error =
        choose_scratch::<()>(64, [Err(io::Error::other("space query failed"))]).unwrap_err();
    assert_eq!(error.to_string(), "space query failed");
}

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
