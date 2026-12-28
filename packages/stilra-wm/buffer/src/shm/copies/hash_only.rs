//! Forced hash-only off-thread SHM jobs (used by downscaled surfaces).

use super::*;
use crate::shm::{
    rows::{self, RowHistory},
    tests::client,
};
use std::os::unix::fs::FileExt;
use stilra_sys::event::Poll;
use stilra_sys_vulkan::vk::Canvas;
use wayland_server::Display;

const W: i32 = 512;
const H: i32 = 512;

struct Fixture {
    bounds: Rect,
    buffer: Buffer,
    poll: Poll,
    copies: ShmCopies<Canvas>,
    history: RowHistory,
}

impl Fixture {
    fn new(fill: u8) -> Self {
        let bounds = Rect::new(0, 0, W, H);
        let display = Display::new().unwrap();
        let buffer = Buffer::test_shm(&client(&display), W, H);
        buffer
            .file
            .write_all_at(&vec![fill; buffer.stride * buffer.h as usize], 0)
            .unwrap();
        let mut history = RowHistory::default();
        let baseline = rows::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
        history.seed(baseline.hashes);

        Self {
            bounds,
            buffer,
            poll: Poll::new().unwrap(),
            copies: ShmCopies::default(),
            history,
        }
    }

    fn copy_rows(
        &mut self,
        damage: Vec<Rect>,
        rows: Option<&RowHistory>,
        waiting: &mut Waiting,
    ) -> Option<Ticket> {
        let wake = Wake {
            poll: &self.poll,
            token: 1,
        };
        let copy = RowCopy {
            surface: 7,
            buffer: &self.buffer,
            damage,
            plain: true,
            rows: rows.unwrap_or(&self.history),
            hash_only: true,
        };

        self.copies.copy_rows(copy, waiting, None, &wake)
    }
}

#[test]
fn hash_only_submits_full_damage_without_staging() {
    let mut fixture = Fixture::new(17);
    let bounds = fixture.bounds;
    let mut waiting = Waiting::default();

    // Full-buffer damage submits a hash-only job with zero staging and produces Prepared::Hashed.
    let ticket = fixture
        .copy_rows(vec![bounds], None, &mut waiting)
        .expect("full-buffer hash-only job must submit");
    assert_eq!(fixture.copies.staging_bytes(), 0);
    fixture.copies.wait(None);
    assert!(ticket.ready());

    match fixture.copies.take(&ticket) {
        Prepared::Hashed {
            damage,
            regions,
            diff,
        } => {
            assert_eq!(damage, [bounds]);
            assert!(regions.is_empty());
            assert_eq!(diff.bands.as_deref(), Some(&[][..]));
        }
        _ => panic!("unchanged hash-only job must return Prepared::Hashed"),
    }

    // Mutate one row -> Prepared::Hashed reports only that single changed band.
    let row = 42usize;
    fixture
        .buffer
        .file
        .write_all_at(
            &vec![99u8; W as usize * 4],
            (row * fixture.buffer.stride) as u64,
        )
        .unwrap();
    let ticket = fixture.copy_rows(vec![bounds], None, &mut waiting).unwrap();
    fixture.copies.wait(None);

    match fixture.copies.take(&ticket) {
        Prepared::Hashed { regions, diff, .. } => {
            assert!(regions.is_empty());
            assert_eq!(
                diff.bands.as_deref(),
                Some(&[Rect::new(0, row as i32, W, 1)][..])
            );
        }
        _ => panic!("single changed row must return Prepared::Hashed"),
    }
}

#[test]
fn hash_only_rejects_partial_damage_and_disabled_history() {
    let mut fixture = Fixture::new(17);
    let bounds = fixture.bounds;
    let mut waiting = Waiting::default();

    // Partial damage must return None so caller falls back safely to inline widening.
    assert!(
        fixture
            .copy_rows(vec![Rect::new(0, 0, 64, 64)], None, &mut waiting)
            .is_none()
    );

    // Disabled RowHistory -> diff.is_none(), so hash_only returns None.
    let mut disabled = RowHistory::default();
    disabled.compared_pixels(false);
    assert!(!disabled.enabled());
    assert!(
        fixture
            .copy_rows(vec![bounds], Some(&disabled), &mut waiting)
            .is_none()
    );
}

#[test]
fn hash_only_in_flight_coalesces_only_when_proven() {
    use std::sync::{Mutex, OnceLock};

    static GATE: Mutex<()> = Mutex::new(());
    static POPPED: OnceLock<()> = OnceLock::new();

    fn blocked(job: Job<Canvas>) -> Done {
        let _ = POPPED.set(());
        let _guard = GATE.lock().unwrap_or_else(|error| error.into_inner());
        run(job)
    }

    let mut fixture = Fixture::new(17);
    fixture.copies.work_with("hash-only-in-flight", blocked);
    let bounds = fixture.bounds;
    let mut waiting = Waiting::default();
    let gate = GATE.lock().unwrap();

    // Job #1 runs on the worker so in_flight > 0 and diff is None for subsequent calls.
    let t1 = fixture
        .copy_rows(vec![bounds], None, &mut waiting)
        .expect("initial hash-only job must submit");
    POPPED.wait();
    assert_eq!(fixture.copies.in_flight(7), 1);

    // Unproven history: !coalesce_proven with diff.is_none() -> copy_rows returns None.
    assert!(!fixture.history.proven());
    assert!(
        fixture
            .copy_rows(vec![bounds], None, &mut waiting)
            .is_none()
    );
    assert_eq!(fixture.copies.in_flight(7), 1);
    assert_eq!(fixture.copies.staging_bytes(), 0);

    // Proven history + partial damage: !coalesce_proven -> still returns None.
    fixture.history.compared_pixels(true);
    assert!(fixture.history.proven());
    assert!(
        fixture
            .copy_rows(vec![Rect::new(0, 0, 64, 64)], None, &mut waiting)
            .is_none()
    );

    // Proven history + full damage: coalesce_proven == true -> queues zero-staging job.
    let t2 = fixture
        .copy_rows(vec![bounds], None, &mut waiting)
        .expect("proven full-damage hash-only commit in flight must queue coalesced job");
    assert_eq!(fixture.copies.in_flight(7), 2);
    assert_eq!(fixture.copies.staging_bytes(), 0);

    drop(gate);
    while fixture.copies.in_flight(7) > 0 {
        fixture.copies.wait(None);
    }

    assert!(t1.ready() && t2.ready());
    assert!(matches!(
        fixture.copies.take(&t1),
        Prepared::Hashed { regions, diff, .. }
            if regions.is_empty() && diff.bands.as_deref() == Some(&[][..])
    ));
    assert!(matches!(
        fixture.copies.take(&t2),
        Prepared::Copied {
            damage,
            regions,
            diff: None,
        } if damage == [bounds] && regions.is_empty()
    ));
}
