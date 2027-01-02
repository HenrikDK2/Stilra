use super::test_client::Pair;
use super::test_client::SourceEvent::{Cancelled, Dropped, Finished};
use wayland_client::protocol::wl_data_device_manager::DndAction;

#[stilra_unit::test]
fn destination_disconnect_after_drop_cancels_once() {
    for version in [1, 2, 3] {
        let mut pair = Pair::new(3, version);
        let offer = pair.start(DndAction::Copy);
        pair.accept(&offer, DndAction::Copy);
        pair.release();
        assert_eq!(pair.events(), [Dropped]);
        pair.disconnect_target();
        pair.pump();
        assert_eq!(pair.events(), [Dropped, Cancelled]);
    }
}

#[stilra_unit::test]
fn explicit_modern_offer_destroy_cancels_once() {
    let mut pair = Pair::new(3, 3);
    let offer = pair.start(DndAction::Copy);
    pair.accept(&offer, DndAction::Copy);
    pair.release();
    offer.destroy();
    pair.pump();
    pair.pump();
    assert_eq!(pair.events(), [Dropped, Cancelled]);
}

#[stilra_unit::test]
fn explicit_legacy_offer_destroy_finishes_once() {
    for version in [1, 2] {
        let mut pair = Pair::new(3, version);
        let offer = pair.start(DndAction::Copy);
        pair.accept(&offer, DndAction::Copy);
        pair.release();
        offer.destroy();
        pair.pump();
        pair.pump();
        assert_eq!(pair.events(), [Dropped, Finished]);
    }
}

#[stilra_unit::test]
fn successful_finish_cannot_be_cancelled_by_later_disposal() {
    for disconnect in [false, true] {
        let mut pair = Pair::new(3, 3);
        let offer = pair.start(DndAction::Copy);
        pair.accept(&offer, DndAction::Copy);
        pair.release();
        offer.finish();
        pair.pump();
        if disconnect {
            pair.disconnect_target();
        } else {
            offer.destroy();
            pair.pump();
        }
        pair.pump();
        assert_eq!(pair.events(), [Dropped, Finished]);
    }
}

#[stilra_unit::test]
fn hover_and_left_offer_disposal_does_not_finish_the_drag() {
    for left in [false, true] {
        for disconnect in [false, true] {
            let mut pair = Pair::new(3, 3);
            let offer = pair.start(DndAction::Copy);
            pair.accept(&offer, DndAction::Copy);
            if left {
                pair.leave_target();
            }
            if disconnect {
                pair.disconnect_target();
            } else {
                offer.destroy();
                pair.pump();
            }
            assert!(pair.state.selection.drag_drop.is_some());
            assert!(pair.events().is_empty());
            pair.release();
            assert_eq!(pair.events(), [Cancelled]);
        }
    }
}

#[stilra_unit::test]
fn ask_dismissal_cancels_for_destroy_and_disconnect() {
    for disconnect in [false, true] {
        let mut pair = Pair::new(3, 3);
        let offer = pair.start(DndAction::Copy | DndAction::Ask);
        pair.accept(&offer, DndAction::Ask);
        pair.release();
        if disconnect {
            pair.disconnect_target();
        } else {
            offer.destroy();
            pair.pump();
        }
        pair.pump();
        assert_eq!(pair.events(), [Dropped, Cancelled]);
    }
}

#[stilra_unit::test]
fn ask_can_choose_copy_and_finish_before_disposal() {
    let mut pair = Pair::new(3, 3);
    let offer = pair.start(DndAction::Copy | DndAction::Ask);
    pair.accept(&offer, DndAction::Ask);
    pair.release();
    offer.set_actions(DndAction::Copy, DndAction::Copy);
    offer.finish();
    offer.destroy();
    pair.pump();
    pair.disconnect_target();
    assert_eq!(pair.events(), [Dropped, Finished]);
}

#[stilra_unit::test]
fn legacy_sources_do_not_gain_post_drop_terminal_events() {
    for version in [1, 2] {
        let mut pair = Pair::new(version, 3);
        let offer = pair.start(DndAction::Copy);
        pair.accept(&offer, DndAction::Copy);
        pair.release();
        pair.disconnect_target();
        assert!(pair.events().is_empty());
    }
}

#[stilra_unit::test]
fn legacy_offers_do_not_require_acceptance_to_drop() {
    for version in [1, 2] {
        let mut pair = Pair::new(3, version);
        let offer = pair.start(DndAction::Copy);
        pair.release();
        assert_eq!(pair.drops(), 1);
        assert_eq!(pair.events(), [Dropped]);
        offer.destroy();
        pair.pump();
        assert_eq!(pair.events(), [Dropped, Finished]);
    }
}

#[stilra_unit::test]
fn modern_offers_still_require_acceptance_to_drop() {
    let mut pair = Pair::new(3, 3);
    let offer = pair.start(DndAction::Copy);
    offer.set_actions(DndAction::Copy, DndAction::Copy);
    pair.pump();
    pair.release();
    assert_eq!(pair.drops(), 0);
    assert_eq!(pair.events(), [Cancelled]);
    offer.destroy();
    pair.pump();
    assert_eq!(pair.events(), [Cancelled]);
}

#[stilra_unit::test]
fn a_failed_drop_cancels_only_modern_sources() {
    for version in [1, 2, 3] {
        let mut pair = Pair::new(version, 3);
        pair.start(DndAction::Copy);
        pair.leave_target();
        pair.release();
        assert_eq!(
            pair.events(),
            if version >= 3 { &[Cancelled][..] } else { &[] }
        );
    }
}
