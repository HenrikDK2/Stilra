//! Idle and off-workspace eviction of pinned `ShmSource` udmabuf imports.
use super::*;

#[stilra_unit::test]
fn off_workspace_shm_import_evicts_releases_budget_and_reimports_cleanly() {
    let mut rig = Rig::new(1);
    let mut buffers = Vec::new();

    for index in 0..64_u64 {
        let buffer = rig.buffer(0);
        let t = index * 100 * MS;
        assert!(rig.import(&buffer, t).is_ok(), "import {index}");
        rig.imports.touch_surface(&buffer.0, 880, t);
        buffers.push(buffer);
    }

    // Client hit its 64-import limit; an extra buffer is rejected.
    let extra = rig.buffer(0);
    let last_t = 63 * 100 * MS;
    assert_eq!(rig.import(&extra, last_t + 100 * MS), Err(Miss::Limits));

    // Surface 880 moves off-workspace: before OFF_WORKSPACE_IDLE_NS the newest stays pinned.
    let before = last_t + OFF_WORKSPACE_IDLE_NS - 1;
    let remaining = rig.imports.purge_idle(before, |_| false, |_| false);
    assert!(rig.imports.slots.contains_key(&buffers[63].0));
    assert_eq!(remaining, Some(1));

    // At OFF_WORKSPACE_IDLE_NS past last use, all off-workspace imports evict and free budget.
    let after = last_t + OFF_WORKSPACE_IDLE_NS;
    assert_eq!(rig.imports.purge_idle(after, |_| false, |_| false), None);
    assert!(!rig.imports.has_imported());

    // Budget was released and evicted WlBuffer remains usable for re-import on future commits.
    let reimport_t = after + 2_000 * MS;
    assert!(rig.import(&buffers[0], reimport_t).is_ok());
    assert!(rig.source(&extra, reimport_t + 100 * MS).is_ok());
}

#[stilra_unit::test]
fn visible_active_surface_never_evicts_while_quiet_visible_evicts_at_visible_idle() {
    let mut rig = Rig::new(1);
    let active = rig.buffer(0);
    let quiet = rig.buffer(0);

    assert_eq!(rig.import(&active, 0), Ok((1, 0)));
    assert_eq!(rig.import(&quiet, 0), Ok((2, 0)));
    rig.imports.touch_surface(&active.0, 10, 0);
    rig.imports.touch_surface(&quiet.0, 20, 0);

    // Active surface commits every 500 ms across 5 seconds: zero re-pins, while quiet evicts.
    let mut now = 0;
    for _ in 0..10 {
        now += 500 * MS;
        assert_eq!(rig.source(&active, now), Ok((1, 0)));
        rig.imports
            .purge_idle(now, |id| id == 10 || id == 20, |_| false);
    }

    assert_eq!(
        rig.fake.attempts.get(),
        2,
        "actively committing visible surface must never re-import"
    );
    assert!(rig.imports.slots.contains_key(&active.0));
    assert!(
        !rig.imports.slots.contains_key(&quiet.0),
        "quiet visible surface must evict once idle past VISIBLE_IDLE_NS"
    );

    // Once active stops committing, it stays pinned until VISIBLE_IDLE_NS and then evicts.
    let deadline = rig
        .imports
        .next_idle_deadline(|id| id == 10, |_| false)
        .expect("deadline scheduled");
    assert_eq!(deadline, now + VISIBLE_IDLE_NS);
    assert_eq!(
        rig.imports
            .purge_idle(deadline - 1, |id| id == 10, |_| false),
        Some(1)
    );
    assert!(rig.imports.slots.contains_key(&active.0));
    assert_eq!(
        rig.imports.purge_idle(deadline, |id| id == 10, |_| false),
        None
    );
    assert!(!rig.imports.has_imported());
}

#[stilra_unit::test]
fn pending_shm_hold_is_protected_from_idle_eviction() {
    let mut rig = Rig::new(1);
    let buf = rig.buffer(0);

    assert_eq!(rig.import(&buf, 0), Ok((1, 0)));
    rig.imports.touch_surface(&buf.0, 42, 0);

    let far_future = VISIBLE_IDLE_NS * 10;
    assert_eq!(
        rig.imports
            .purge_idle(far_future, |_| false, |key| *key == buf.0),
        None
    );
    assert!(
        rig.imports.slots.contains_key(&buf.0),
        "pending GPU copy must keep its import slot"
    );
    assert_eq!(
        rig.imports
            .next_idle_deadline(|_| false, |key| *key == buf.0),
        None
    );

    // Once the pending hold finishes, the next idle purge evicts it immediately.
    assert_eq!(
        rig.imports.purge_idle(far_future, |_| false, |_| false),
        None
    );
    assert!(!rig.imports.has_imported());
}
