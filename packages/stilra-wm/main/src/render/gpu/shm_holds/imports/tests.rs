//! The import state of client buffers, with a fake import layer in place of udmabuf and Vulkan.
use super::*;
use crate::testing::scene::Scene;
use std::cell::Cell;
use stilra_sys_dmabuf::shm_route::{fault, latch};

const MS: u64 = 1_000_000;

fn layout() -> Layout {
    Layout {
        offset: 0,
        stride: 512,
        width: 128,
        height: 128,
    }
}

/// The import steps of `Canvas::import_shm_step` in order, failing where the
/// `WM_TEST_SHM_IMPORT_FAULT` spec of this thread says, like the real ones. Counts attempts.
#[derive(Default)]
struct Fake {
    attempts: Cell<u32>,
}

impl Fake {
    fn import(&self, layout: &Layout, _limit: u64) -> Result<(u32, usize, u64), (bool, Cause)> {
        self.attempts.set(self.attempts.get() + 1);

        for step in [
            Step::VkCaps,
            Step::ImageCreate,
            Step::FdProps,
            Step::MemoryType,
            Step::Allocate,
            Step::Bind,
        ] {
            if let Some(errno) = fault::fault(step) {
                return Err((false, Cause::new(step, errno)));
            }
        }

        Ok((self.attempts.get(), 0, layout.span().unwrap()))
    }
}

/// Clears the fault spec of the thread when a test ends, however it ends.
struct Faults;

impl Faults {
    fn set(spec: &str) -> Self {
        fault::set(Some(spec));

        Self
    }
}

impl Drop for Faults {
    fn drop(&mut self) {
        fault::set(None);
    }
}

struct Rig {
    scene: Scene,
    imports: Imports<u32>,
    fake: Fake,
}

impl Rig {
    fn new(clients: usize) -> Self {
        Self {
            scene: Scene::new(clients),
            imports: Imports::default(),
            fake: Fake::default(),
        }
    }

    /// A buffer of `client` and what a first import of it pins.
    fn buffer(&self, client: usize) -> (ObjectId, (Layout, ClientId)) {
        let buffer = self.scene.test_buffer(client);

        (buffer.id(), (layout(), buffer.client().unwrap().id()))
    }

    /// The apply-time import of the buffer; the fake layer answers when it is asked.
    fn source(
        &mut self,
        buffer: &(ObjectId, (Layout, ClientId)),
        now: u64,
    ) -> Result<(u32, usize), Miss> {
        let fake = &self.fake;

        self.imports.import_with(
            buffer.0.clone(),
            Some(buffer.1.clone()),
            now,
            |layout, limit| fake.import(layout, limit),
        )
    }

    /// Two commits applied: the second one imports.
    fn import(
        &mut self,
        buffer: &(ObjectId, (Layout, ClientId)),
        now: u64,
    ) -> Result<(u32, usize), Miss> {
        assert_eq!(self.source(buffer, now), Err(Miss::SeenOnce));

        self.source(buffer, now)
    }
}

#[stilra_unit::test]
fn each_buffer_has_its_own_state_from_first_sight_to_import() {
    let mut rig = Rig::new(1);
    let (first, second) = (rig.buffer(0), rig.buffer(0));

    // A commit is seen when prepared; the next preparation is the second commit.
    assert_eq!(
        rig.imports
            .expect(first.0.clone(), Some(first.1.clone()), 0),
        Err(Miss::SeenOnce)
    );
    assert_eq!(
        rig.imports
            .expect(first.0.clone(), Some(first.1.clone()), 0),
        Ok(())
    );
    // Another buffer starts from nothing.
    assert_eq!(
        rig.imports
            .expect(second.0.clone(), Some(second.1.clone()), 0),
        Err(Miss::SeenOnce)
    );

    // Prepared twice, it imports as soon as a commit applies.
    assert_eq!(rig.source(&first, 0), Ok((1, 0)));
    assert_eq!(rig.fake.attempts.get(), 1);
    // Imported buffers answer from their slot: no second attempt, the same import.
    assert_eq!(rig.source(&first, MS), Ok((1, 0)));
    assert_eq!(
        rig.imports
            .expect(first.0.clone(), Some(first.1.clone()), MS),
        Ok(())
    );
    assert_eq!(rig.fake.attempts.get(), 1);
    assert_eq!(rig.import(&second, MS), Ok((2, 0)));

    // A buffer no hold is worth is never imported and keeps no slot.
    let small = rig.buffer(0);
    assert_eq!(rig.imports.expect(small.0, None, 0), Err(Miss::Small));
    assert_eq!(rig.imports.slots.len(), 2);
}

#[stilra_unit::test]
fn applying_the_commit_preserves_the_layout_rejection_seen_in_preparation() {
    let mut rig = Rig::new(1);
    let mut buffer = rig.buffer(0);
    buffer.1.0.stride = 1;
    for (time, miss) in [(0, Miss::SeenOnce), (1, Miss::Layout), (2, Miss::Layout)] {
        assert_eq!(
            rig.imports
                .expect(buffer.0.clone(), Some(buffer.1.clone()), time),
            Err(miss),
        );
    }

    assert_eq!(rig.source(&buffer, MS), Err(Miss::Layout));
    assert_eq!(rig.source(&buffer, 2 * MS), Err(Miss::Layout));
    assert_eq!(rig.fake.attempts.get(), 0);
}

#[stilra_unit::test]
fn forget_drops_the_slot_and_the_clients_charge() {
    let mut rig = Rig::new(1);
    let mut kept = Vec::new();

    // Rate limited to 16 a second: spread over time.
    for index in 0..64_u64 {
        let buffer = rig.buffer(0);
        assert!(
            rig.import(&buffer, index * 100 * MS).is_ok(),
            "import {index}"
        );
        kept.push(buffer);
    }

    let extra = rig.buffer(0);
    assert_eq!(rig.import(&extra, 7_000 * MS), Err(Miss::Limits));

    rig.imports.forget(&kept[0].0);
    assert!(!rig.imports.slots.contains_key(&kept[0].0));
    assert_eq!(rig.source(&extra, 7_100 * MS).map(|source| source.1), Ok(0));

    // Forgetting a buffer that was only seen, or twice, is harmless.
    rig.imports.forget(&kept[0].0);
    rig.imports.forget(&extra.0);
    assert_eq!(rig.imports.slots.len(), 63);
}

#[stilra_unit::test]
fn buffers_created_and_destroyed_leave_nothing_behind() {
    let mut rig = Rig::new(1);

    for index in 0..1_000_u64 {
        let buffer = rig.buffer(0);

        assert!(rig.import(&buffer, index * 100 * MS).is_ok());
        rig.imports.forget(&buffer.0);
    }

    assert!(rig.imports.slots.is_empty());

    // The charge went with each buffer: the client still has its whole share.
    let live: Vec<_> = (0..64_u64).map(|_| rig.buffer(0)).collect();

    for (index, buffer) in live.iter().enumerate() {
        assert!(
            rig.import(buffer, (100_000 + index as u64 * 100) * MS)
                .is_ok()
        );
    }
}

#[stilra_unit::test]
fn a_hard_failure_refuses_the_buffer_for_good() {
    let mut rig = Rig::new(1);
    let buffer = rig.buffer(0);
    let _faults = Faults::set("allocate=22");

    assert_eq!(rig.import(&buffer, 0), Err(Miss::Refused));
    assert_eq!(rig.fake.attempts.get(), 1);
    assert_eq!(
        rig.imports.slots.get(&buffer.0).map(Slot::name),
        Some("refused")
    );

    // Not tried again, even once the fault is gone.
    drop(_faults);
    assert_eq!(rig.source(&buffer, 1_000_000 * MS), Err(Miss::Refused));
    assert_eq!(rig.fake.attempts.get(), 1);
    assert_eq!(rig.imports.cause, Cause::new(Step::Allocate, 22));
}

#[stilra_unit::test]
fn a_transient_failure_waits_longer_after_each_failure_then_recovers() {
    let mut rig = Rig::new(1);
    let buffer = rig.buffer(0);
    let faults = Faults::set("bind=12");

    assert_eq!(rig.import(&buffer, 0), Err(Miss::Refused));
    assert_eq!(rig.fake.attempts.get(), 1);

    // Inside the wait nothing is attempted and the cause stays visible.
    assert_eq!(rig.source(&buffer, latch::RETRY_NS - 1), Err(Miss::Refused));
    assert_eq!(rig.imports.cause, Cause::new(Step::Bind, 12));
    assert_eq!(rig.fake.attempts.get(), 1);

    // After it the buffer is tried again, and fails for twice as long.
    let second = latch::RETRY_NS;
    assert_eq!(rig.source(&buffer, second), Err(Miss::Refused));
    assert_eq!(rig.fake.attempts.get(), 2);
    assert_eq!(
        rig.source(&buffer, second + 2 * latch::RETRY_NS - 1),
        Err(Miss::Refused)
    );
    assert_eq!(rig.fake.attempts.get(), 2);

    // The fault clears: the retry imports it.
    drop(faults);
    assert_eq!(
        rig.source(&buffer, second + 2 * latch::RETRY_NS),
        Ok((3, 0))
    );
    assert_eq!(
        rig.source(&buffer, second + 3 * latch::RETRY_NS),
        Ok((3, 0))
    );
}

#[stilra_unit::test]
fn a_transient_device_failure_latches_for_every_client_until_it_passes() {
    let mut rig = Rig::new(2);
    let (a, b) = (rig.buffer(0), rig.buffer(1));
    let faults = Faults::set("vk-caps=12");

    assert_eq!(rig.import(&a, 0), Err(Miss::Refused));
    assert_eq!(rig.fake.attempts.get(), 1);

    // The device failed, not the buffer: others wait out the latch without trying.
    assert_eq!(rig.source(&b, MS), Err(Miss::Refused));
    assert_eq!(rig.fake.attempts.get(), 1);
    assert_eq!(rig.imports.cause, Cause::new(Step::VkCaps, 12));

    drop(faults);
    assert_eq!(rig.import(&b, latch::RETRY_NS + MS), Ok((2, 0)));
}

#[stilra_unit::test]
fn a_permanent_device_failure_latches_for_good() {
    let mut rig = Rig::new(2);
    let (a, b) = (rig.buffer(0), rig.buffer(1));
    let faults = Faults::set("vk-caps=95");

    assert_eq!(rig.import(&a, 0), Err(Miss::Refused));
    drop(faults);

    assert_eq!(rig.source(&b, 1_000_000 * MS), Err(Miss::Refused));
    assert_eq!(rig.imports.cause, Cause::new(Step::VkCaps, 95));
    assert_eq!(rig.fake.attempts.get(), 1);
}

/// Client A's buffers fail at every per-buffer step, with every errno, again and again;
/// client B's first import still goes through the whole way.
#[stilra_unit::test]
fn one_clients_failures_never_block_another_client() {
    let mut rig = Rig::new(2);
    let mut now = 0;

    for step in [
        "image-create",
        "fd-props",
        "memory-type",
        "allocate",
        "bind",
    ] {
        for errno in [22, 5, 12, 16] {
            let _faults = Faults::set(&format!("{step}={errno}"));
            let bad = rig.buffer(0);

            now += 2_000 * MS;
            assert_eq!(rig.import(&bad, now), Err(Miss::Refused), "{step} {errno}");
        }
    }

    let good = rig.buffer(1);
    let before = rig.fake.attempts.get();

    now += MS;
    assert_eq!(rig.import(&good, now), Ok((before + 1, 0)));
}

impl<S> Slot<S> {
    fn name(&self) -> &'static str {
        match self {
            Self::Seen(_) => "seen",
            Self::Imported { .. } => "imported",
            Self::Refused(_) => "refused",
            Self::Backoff { .. } => "backoff",
            Self::Unwritten { .. } => "unwritten",
            Self::InvalidLayout => "layout",
        }
    }
}

mod idle;
