use super::*;

const VALID: [u8; Original::SIZE] = [1, 9, 10, 8, 24, 0, 0, 0, 30, 0, 0, 0, 77, 0, 0, 0];

#[stilra_unit::test]
fn rejects_stale_future_truncated_and_unbounded_records() {
    let original = Original::parse(VALID).unwrap();
    assert_eq!(original.bytes(), VALID);
    let mut bytes = 42_u64.to_le_bytes().to_vec();
    bytes.extend(VALID);
    assert_eq!(Original::fresh(&bytes, 43).unwrap(), original);
    assert!(Original::fresh(&bytes, 41).is_err());
    assert!(Original::fresh(&bytes, 5_000_000_042).is_err());
    for end in 0..bytes.len() {
        assert!(Original::fresh(&bytes[..end], 42).is_err());
    }
    bytes.push(0);
    assert!(Original::fresh(&bytes, 42).is_err());
    for (index, value) in [(0, 64), (1, 16), (2, 0), (3, 0), (3, 17), (4, 0), (8, 0)] {
        let mut bad = VALID;
        bad[index] = value;
        assert!(Original::parse(bad).is_err());
    }
    let mut absent = VALID;
    absent[2..4].fill(0);
    assert!(Original::parse(absent).is_ok());
}

#[stilra_unit::test]
fn confirmation_required_before_publication() {
    let neutral = Scanout {
        framebuffer: 44,
        mode: 43,
    };
    for confirm in [false, true] {
        let (mut client, server) = UnixStream::pair().unwrap();
        let thread = std::thread::spawn(move || {
            let mut original = None;
            let result = service::exchange(server, peercred::effective_uid(), Ok, |v| {
                original = Some(v);
                Ok(())
            });
            (original, result)
        });
        client.write_all(&VALID).unwrap();
        expect(&mut client, b'R').unwrap();
        if confirm {
            acknowledge(client, neutral).unwrap();
        } else {
            drop(client);
        }
        let (saved, result) = thread.join().unwrap();
        assert_eq!(
            saved,
            confirm.then(|| (Original::parse(VALID).unwrap(), neutral))
        );
        assert_eq!(result.ok(), confirm.then_some(1));
    }
}

#[stilra_unit::test]
fn wrong_peer_or_open_failure_never_publishes() {
    for wrong in [true, false] {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(&VALID).unwrap();
        let uid = peercred::effective_uid() ^ u32::from(wrong);
        let result = service::exchange(
            server,
            uid,
            |_| {
                assert!(!wrong);
                Err::<(), _>(io::ErrorKind::NotFound.into())
            },
            |_| panic!("published before ready"),
        );
        assert!(result.is_err());
    }
}

#[stilra_unit::test]
fn sdr_and_automatic_hdr_validate_matching_originals() {
    use stilra_sys_display::drm;
    use wm_kms::plan::hdr::{ConnectorPlan, Request};
    let property = |value| drm::Property {
        id: 1,
        value,
        flags: 0,
        values: vec![],
        enums: vec![],
    };
    let mut props = drm::Properties::from([
        ("CRTC_ID".to_string(), property(30)),
        (drm::COLORSPACE.to_string(), property(0)),
        (drm::HDR_OUTPUT_METADATA.to_string(), property(0)),
    ]);
    let record =
        |saved, props: &drm::Properties| Original::from_properties(1, 24, 30, saved, props);
    let setting = |props: &drm::Properties| {
        let config = ConnectorPlan::new(Request::Auto, None, props, &[], &Default::default(), 100);
        Original::saved_bpc(&config)
    };
    let without_bpc = setting(&props).unwrap();
    assert_eq!(without_bpc, 0);
    assert!(record(without_bpc, &props).is_ok());
    props.insert(
        drm::MAX_BPC.to_string(),
        drm::Property {
            values: vec![6, 12],
            ..property(8)
        },
    );
    let original = setting(&props).unwrap();
    assert_eq!(original, 8);
    assert!(record(without_bpc, &props).is_err());
    let sdr = record(original, &props).unwrap();
    assert!(record(16, &props).is_err());
    props.get_mut(drm::MAX_BPC).unwrap().value = 10;
    props.get_mut(drm::COLORSPACE).unwrap().value = 9;
    props.get_mut(drm::HDR_OUTPUT_METADATA).unwrap().value = 77;
    let active_hdr = record(original, &props).unwrap();
    assert_eq!(active_hdr.bytes(), VALID);
    assert_ne!(sdr, active_hdr);
    assert!(setting(&props).is_err());
    assert!(Original::from_properties(1, 24, 31, original, &props).is_err());
}

#[stilra_unit::test]
fn scanout_requires_both_neutral_framebuffer_and_mode() {
    let neutral = Scanout {
        framebuffer: 44,
        mode: 43,
    };
    let packet = neutral.bytes();
    assert_eq!(Scanout::parse(packet).unwrap(), neutral);
    for offset in [0, 4] {
        let mut changed = packet;
        changed[offset] = 40;
        assert_ne!(Scanout::parse(changed).unwrap(), neutral);
        changed[offset] = 0;
        assert!(Scanout::parse(changed).is_err());
    }
}

#[stilra_unit::test]
fn old_records_still_inherit_and_only_drop_the_content_bit() {
    let neutral = Scanout {
        framebuffer: 44,
        mode: 43,
    };
    // A record written before the bit existed keeps its full, unchanged length.
    assert_eq!(neutral.bytes().len(), 8);
    let old = Scanout::parse(neutral.bytes()).unwrap();
    assert_eq!(old.split(), (neutral, false));
    let new = Scanout::parse(neutral.marked(true).bytes()).unwrap();
    assert_eq!(new.split(), (neutral, true));
    assert_eq!(neutral.marked(false), neutral);
}

#[stilra_unit::test]
fn the_keeper_publishes_the_content_bit_verbatim() {
    let marked = Scanout {
        framebuffer: 44,
        mode: 43,
    }
    .marked(true);
    let (mut client, server) = UnixStream::pair().unwrap();
    let thread = std::thread::spawn(move || {
        let mut saved = None;
        let result = service::exchange(server, peercred::effective_uid(), Ok, |v| {
            saved = Some(v.1);
            Ok(())
        });
        (saved, result)
    });
    client.write_all(&VALID).unwrap();
    expect(&mut client, b'R').unwrap();
    acknowledge(client, marked).unwrap();
    let (saved, result) = thread.join().unwrap();
    assert!(result.is_ok());
    assert_eq!(saved.map(Scanout::split).map(|v| v.1), Some(true));
}

#[stilra_unit::test]
fn skipping_the_reveal_needs_both_content_and_retained() {
    assert!(showing(true, true));
    assert!(!showing(true, false));
    assert!(!showing(false, true));
    assert!(!showing(false, false));
}
