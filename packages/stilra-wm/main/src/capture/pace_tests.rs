//! State changes between a real worker write and its Wayland completion.

#[path = "pace_test_client.rs"]
mod client;
#[path = "pace_test_events.rs"]
mod events;

use client::{Harness, Opened, Source};
use stilra_test::{HANG_TIMEOUT, Watchdog};

const OLD: [u8; 4] = [0x11, 0x55, 0x99, 0xff];
const NEW: [u8; 4] = [0x99, 0x55, 0x11, 0xff];

#[derive(Clone, Copy, Debug)]
enum Change {
    Private,
    Pause,
}

impl Change {
    fn request(self, objects: &Opened, on: bool) {
        match self {
            Self::Private => objects.manager.set_private(u32::from(on)),
            Self::Pause => objects.session.pause(u32::from(on)),
        }
    }

    fn pixel(self) -> [u8; 4] {
        match self {
            Self::Private => [0x20, 0x20, 0x20, 0xff],
            Self::Pause => [0x40, 0x40, 0x40, 0xff],
        }
    }
}

fn masked_completion(change: Change) {
    for source in Source::ALL {
        let _watchdog = Watchdog::start("capture state transition", HANG_TIMEOUT);
        let mut harness = Harness::new();
        let objects = harness.open(source);
        harness.start_copy(OLD, 1);
        change.request(&objects, true);
        harness.pump();
        harness.finish_copy();
        harness.assert_suppressed();
        harness.start_copy(NEW, 2);
        harness.finish_copy();
        harness.assert_frame(change.pixel(), 2);
    }
}

#[stilra_unit::test]
fn private_discards_pending_pixels_for_every_source() {
    masked_completion(Change::Private);
}

#[stilra_unit::test]
fn pause_discards_pending_pixels_for_every_source() {
    masked_completion(Change::Pause);
}

#[stilra_unit::test]
fn rapid_private_and_pause_toggles_do_not_revive_pending_pixels() {
    for source in Source::ALL {
        for change in [Change::Private, Change::Pause] {
            let _watchdog = Watchdog::start("rapid capture state transition", HANG_TIMEOUT);
            let mut harness = Harness::new();
            let objects = harness.open(source);
            harness.start_copy(OLD, 1);
            change.request(&objects, true);
            change.request(&objects, false);
            harness.pump();
            harness.finish_copy();
            harness.assert_suppressed();
            harness.start_copy(NEW, 2);
            harness.finish_copy();
            harness.assert_frame(NEW, 2);
        }
    }
}

#[stilra_unit::test]
fn lock_discards_pending_pixels_and_delivers_black_for_every_source() {
    for source in Source::ALL {
        for already_private in [false, true] {
            let _watchdog = Watchdog::start("capture lock transition", HANG_TIMEOUT);
            let mut harness = Harness::new();
            let objects = harness.open(source);
            if already_private {
                objects.manager.set_private(1);
                harness.pump();
            }
            harness.start_copy(OLD, 1);
            let _lock = harness.lock();
            harness.finish_copy();
            harness.assert_suppressed();
            harness.start_copy(NEW, 2);
            harness.finish_copy();
            harness.assert_frame([0, 0, 0, 0xff], 2);
        }
    }
}
