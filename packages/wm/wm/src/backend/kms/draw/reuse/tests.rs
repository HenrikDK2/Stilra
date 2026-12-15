use super::super::plan::hdr::Setting;
use super::*;

fn props(entries: &[(&str, u64)]) -> Properties {
    entries
        .iter()
        .enumerate()
        .map(|(index, &(key, value))| {
            (
                key.to_owned(),
                drm::Property {
                    id: index as u32 + 1,
                    value,
                    flags: 0,
                    values: vec![],
                    enums: vec![],
                },
            )
        })
        .collect()
}

#[test]
fn only_reuse_the_active_route_with_unchanged_color_and_vrr() {
    let mut crtc = props(&[("ACTIVE", 1), ("MODE_ID", 7), (drm::VRR_ENABLED, 0)]);
    let mut connector = props(&[
        ("CRTC_ID", 8),
        (drm::MAX_BPC, 10),
        (drm::COLORSPACE, 9),
        ("link-status", 0),
    ]);
    let settings = [
        Setting {
            key: drm::MAX_BPC,
            id: 2,
            previous: 8,
            value: 10,
            sdr: 8,
        },
        Setting {
            key: drm::COLORSPACE,
            id: 3,
            previous: 0,
            value: 9,
            sdr: 0,
        },
    ];
    assert!(matches_link(8, &crtc, &connector, &settings, false));
    assert!(!matches_link(8, &crtc, &connector, &settings, true));
    for (key, value) in [
        ("CRTC_ID", 7),
        (drm::MAX_BPC, 8),
        (drm::COLORSPACE, 0),
        ("link-status", 1),
    ] {
        let old = std::mem::replace(&mut connector.get_mut(key).unwrap().value, value);
        assert!(!matches_link(8, &crtc, &connector, &settings, false));
        connector.get_mut(key).unwrap().value = old;
    }
    for key in ["ACTIVE", "MODE_ID"] {
        let previous = crtc.remove(key).unwrap();
        assert!(!matches_link(8, &crtc, &connector, &settings, false));
        crtc.insert(key.to_owned(), previous);
    }
}

#[test]
fn blob_identity_is_by_contents_and_missing_data_falls_back() {
    assert!(same_blob(0, 0, |_| unreachable!()));
    assert!(!same_blob(0, 1, |_| unreachable!()));
    assert!(!same_blob(1, 0, |_| unreachable!()));
    assert!(same_blob(7, 9, |_| Ok(vec![1, 2])));
    assert!(!same_blob(7, 9, |id| Ok(id.to_ne_bytes().to_vec())));
    assert!(!same_blob(7, 9, |_| Err(io::Error::other("stale"))));
}

#[test]
fn only_a_successful_test_and_flip_skip_the_normal_modeset() {
    for fail in [Some(1), Some(2), None] {
        let mut calls = vec![];
        let reused = submit(42, |flags, seq| {
            calls.push((flags, seq));
            if Some(calls.len()) == fail {
                Err(io::Error::other("refused"))
            } else {
                Ok(())
            }
        });
        assert_eq!(reused, fail.is_none());
        let expected = [(drm::TEST_ONLY, 0), (drm::PAGE_FLIP_EVENT, 42)];
        assert_eq!(calls, &expected[..fail.unwrap_or(2)]);
    }
}
