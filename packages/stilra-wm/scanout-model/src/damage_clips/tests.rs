use super::*;

fn word(bytes: &[u8], index: usize) -> i32 {
    i32::from_ne_bytes(
        bytes[index * 4..index * 4 + 4]
            .try_into()
            .expect("four bytes per word"),
    )
}

#[test]
fn partial_damage_encodes_corner_pairs() {
    let bounds = Rect::new(0, 0, 100, 50);
    let bytes = encode(&[Rect::new(10, 5, 20, 8)], bounds).expect("partial damage has clips");

    assert_eq!(bytes.len(), RECT_BYTES);
    assert_eq!([0, 1, 2, 3].map(|i| word(&bytes, i)), [10, 5, 30, 13]);
}

#[test]
fn full_empty_and_many_rects_send_no_clips() {
    let bounds = Rect::new(0, 0, 100, 50);

    assert!(encode(&[], bounds).is_none());
    assert!(encode(&[bounds], bounds).is_none());
    assert!(encode(&[Rect::new(-5, -5, 200, 100)], bounds).is_none());

    let many = vec![Rect::new(0, 0, 1, 1); MAX_RECTS + 1];
    assert!(encode(&many, bounds).is_none());
}

#[test]
fn modeset_does_not_disarm_reused_flip_damage_clips() {
    let bounds = Rect::new(0, 0, 100, 50);
    let mut clips = Clips {
        last_landed: Some(ClipSource::Dumb),
        ..Default::default()
    };
    let mut flip_sets = Vec::new();
    let mut destroyed = Vec::new();

    // Frame 1: arm a damage-clip blob in the reused `self.flip` request.
    clips.begin();
    clips.record(ClipSource::Dumb, [Rect::new(10, 5, 20, 8)].into_iter());
    clips
        .attach_with(
            bounds,
            false,
            |_| Some(42),
            |value| {
                flip_sets.push(value);
                Ok(())
            },
        )
        .expect("the fake set succeeds");
    assert_eq!(flip_sets, [42]);
    assert!(clips.armed);
    clips.committed_with(true, |blob| destroyed.push(blob));
    assert_eq!(destroyed, [42]);

    // Frame 2: modeset commits `initial`, not `self.flip`; `self.armed` must stay true.
    clips.begin();
    clips
        .attach_with(
            bounds,
            true,
            |_| panic!("modeset must not create damage clips"),
            |_| panic!("modeset must not clear flip armed state"),
        )
        .expect("the fake set succeeds");
    assert!(clips.armed);
    clips.committed_with(true, |_| {});

    // Frame 3: next normal flip with no clips must reset `self.flip` to 0.
    clips.begin();
    clips
        .attach_with(
            bounds,
            false,
            |_| None,
            |value| {
                flip_sets.push(value);
                Ok(())
            },
        )
        .expect("the fake set succeeds");
    assert_eq!(flip_sets, [42, 0]);
    assert!(!clips.armed);
}

#[test]
fn failed_attach_set_preserves_armed_and_retains_blob_for_cleanup() {
    let bounds = Rect::new(0, 0, 100, 50);
    let mut clips = Clips {
        last_landed: Some(ClipSource::Dumb),
        ..Default::default()
    };
    clips.begin();
    clips.record(ClipSource::Dumb, [Rect::new(10, 5, 20, 8)].into_iter());
    let err = clips
        .attach_with(
            bounds,
            false,
            |_| Some(77),
            |_| Err(std::io::Error::other("set failed")),
        )
        .expect_err("the failing set is returned");
    assert_eq!(err.to_string(), "set failed");
    assert!(!clips.armed);
    assert_eq!(clips.blob, Some(77));

    let mut destroyed = Vec::new();
    clips.committed_with(false, |blob| destroyed.push(blob));
    assert_eq!(destroyed, [77]);
}

#[test]
fn source_transition_disarms_clips_until_next_steady_frame() {
    let bounds = Rect::new(0, 0, 100, 50);
    let mut clips = Clips {
        last_landed: Some(ClipSource::Gpu),
        ..Default::default()
    };
    let mut sets = Vec::new();

    // Steady Gpu frame arms clips.
    clips.begin();
    clips.scratch().push(Rect::new(4, 4, 16, 16));
    clips.commit_scratch(ClipSource::Gpu);
    clips
        .attach_with(
            bounds,
            false,
            |_| Some(99),
            |v| {
                sets.push(v);
                Ok(())
            },
        )
        .expect("the fake set succeeds");
    clips.committed_with(true, |_| {});
    assert_eq!(sets, [99]);
    assert!(clips.armed);

    // Transition Gpu -> Direct must clear clips to 0 (full frame), not send partial clips.
    clips.begin();
    clips.record(ClipSource::Direct, [Rect::new(1, 1, 8, 8)].into_iter());
    clips
        .attach_with(
            bounds,
            false,
            |_| panic!("source switch must not create clips"),
            |v| {
                sets.push(v);
                Ok(())
            },
        )
        .expect("the fake set succeeds");
    clips.committed_with(true, |_| {});
    assert_eq!(sets, [99, 0]);
    assert!(!clips.armed);

    // Second consecutive Direct frame may arm clips again.
    clips.begin();
    clips.record(ClipSource::Direct, [Rect::new(1, 1, 8, 8)].into_iter());
    clips
        .attach_with(
            bounds,
            false,
            |_| Some(100),
            |v| {
                sets.push(v);
                Ok(())
            },
        )
        .expect("the fake set succeeds");
    assert_eq!(sets, [99, 0, 100]);
}
