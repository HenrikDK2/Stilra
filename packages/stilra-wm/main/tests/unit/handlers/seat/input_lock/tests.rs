//! Ordinary wire events and the existing constraint owner across geometry/focus changes.
use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_input_base::input::pointer::grab::PointerGrabState as _;
use wm_window_ops::arrange::ArrangeState as _;
pub(crate) mod fixture;
pub(crate) mod protocol;

use fixture::{Fixture, LIFETIMES, MODES, Mode};
use protocol::manager::Lifetime;
use wm_core::layout::Rect;
use wm_input_base::input::pointer::constrain::{ConstrainMotionState as _, Motion};

#[stilra_unit::test]
fn focus_loss_notifies_without_motion_and_respects_lifetime() {
    for mode in MODES {
        for lifetime in LIFETIMES {
            let mut fixture = Fixture::new();
            let _constraint = fixture.constraint(mode, lifetime);
            assert_eq!(fixture.events(), [true]);
            let position = fixture.state.pointer.hover.position;
            let over = fixture.state.pointer.hover.over.clone();
            fixture.focus(1);
            assert_eq!(fixture.events(), [false], "{mode:?} {lifetime:?}");
            fixture.focus(0);
            assert_eq!(
                fixture.events(),
                if lifetime == Lifetime::Persistent {
                    vec![true]
                } else {
                    vec![]
                }
            );
            assert_eq!(fixture.state.pointer.hover.position, position);
            assert_eq!(fixture.state.pointer.hover.over, over);
        }
    }
}

#[stilra_unit::test]
fn arrangement_retires_empty_content_without_motion() {
    for mode in MODES {
        for lifetime in LIFETIMES {
            let mut fixture = Fixture::new();
            let _constraint = fixture.constraint(mode, lifetime);
            assert_eq!(fixture.events(), [true]);
            let focused = fixture.state.focused.clone();
            let over = fixture.state.pointer.hover.over.clone();
            let position = fixture.state.pointer.hover.position;
            fixture.arrange_size(4, 100);
            assert!(fixture.surface().content().is_empty());
            assert_eq!(fixture.state.focused, focused);
            assert_eq!(fixture.state.pointer.hover.over, over);
            assert_eq!(fixture.state.pointer.hover.position, position);
            assert_eq!(fixture.events(), [false], "{mode:?} {lifetime:?}");
            assert!(fixture.state.pointer.lock.active_constraint().is_none());
            fixture.arrange_size(100, 100);
            assert_eq!(
                fixture.events(),
                if lifetime == Lifetime::Persistent {
                    vec![true]
                } else {
                    vec![]
                }
            );
        }
    }
}

#[stilra_unit::test]
fn empty_content_waits_for_its_first_activation() {
    for mode in MODES {
        for lifetime in LIFETIMES {
            let mut fixture = Fixture::new();
            fixture.arrange_size(100, 4);
            assert!(fixture.surface().content().is_empty());
            let _constraint = fixture.constraint(mode, lifetime);
            assert!(fixture.events().is_empty(), "{mode:?} {lifetime:?}");
            fixture.arrange_size(100, 100);
            assert_eq!(fixture.events(), [true]);
            fixture.state.arrange();
            fixture.pump();
            assert!(fixture.events().is_empty());
        }
    }
}

#[stilra_unit::test]
fn unmap_retires_a_constraint_without_a_button_grab_or_motion() {
    for mode in MODES {
        for lifetime in LIFETIMES {
            let mut fixture = Fixture::new();
            let _constraint = fixture.constraint(mode, lifetime);
            assert_eq!(fixture.events(), [true]);
            assert_eq!(fixture.state.seat.pointer_focus.buttons_held, 0);
            let position = fixture.state.pointer.hover.position;
            fixture.unmap();
            assert_eq!(fixture.state.pointer.hover.position, position);
            assert_eq!(fixture.events(), [false], "{mode:?} {lifetime:?}");
            assert!(fixture.state.pointer.lock.active_constraint().is_none());
        }
    }
}

#[stilra_unit::test]
fn pointer_leave_retires_once_and_only_persistent_reactivates() {
    for mode in MODES {
        for lifetime in LIFETIMES {
            let mut fixture = Fixture::new();
            let _constraint = fixture.constraint(mode, lifetime);
            assert_eq!(fixture.events(), [true]);
            fixture.state.pointer_leave();
            fixture.pump();
            assert_eq!(fixture.events(), [false]);
            assert_eq!(fixture.peer.probe.leaves, 1);
            fixture.state.pointer_leave();
            fixture.pump();
            assert!(fixture.events().is_empty());
            fixture.return_pointer();
            assert_eq!(
                fixture.events(),
                if lifetime == Lifetime::Persistent {
                    vec![true]
                } else {
                    vec![]
                }
            );
        }
    }
}

#[stilra_unit::test]
fn destroyed_constraint_releases_motion_and_allows_a_replacement() {
    for mode in MODES {
        let mut fixture = Fixture::new();
        let constraint = fixture.constraint(mode, Lifetime::Persistent);
        assert_eq!(fixture.events(), [true]);
        constraint.destroy();
        fixture.pump();
        assert!(fixture.state.pointer.lock.active_constraint().is_none());
        fixture.state.motion(2, 150.0, 150.0);
        fixture.state.flush_motion();
        fixture.pump();
        assert_eq!(fixture.state.pointer.hover.position, (150.0, 150.0));
        assert!(!fixture.peer.probe.motions.is_empty());
        let _replacement = fixture.constraint(mode, Lifetime::Persistent);
        assert_eq!(fixture.events(), [true]);
    }
}

#[stilra_unit::test]
fn relative_motion_keeps_its_recipient_when_geometry_is_ineligible() {
    for mode in MODES {
        let mut fixture = Fixture::new();
        fixture.relative_pointer();
        let _constraint = fixture.constraint(mode, Lifetime::Persistent);
        assert_eq!(fixture.events(), [true]);
        fixture.surface().rect = Some(Rect::new(100, 100, 4, 100));
        let result = fixture
            .state
            .constrain_motion(2, (122.0, 123.0), (2.0, 3.0), (1.0, 1.5));
        fixture.pump();
        assert_eq!(fixture.peer.probe.relative, [(2.0, 3.0, 1.0, 1.5)]);
        assert_eq!(fixture.events(), [false], "{mode:?}");
        let Motion::To(x, y) = result else {
            panic!("empty content must not hold motion");
        };
        assert_eq!((x, y), (122.0, 123.0));
    }
}

#[stilra_unit::test]
fn unmapped_or_unplaced_surfaces_cannot_activate_a_constraint() {
    for mode in MODES {
        for mapped in [false, true] {
            let mut fixture = Fixture::new();
            if mapped {
                fixture.surface().rect = None;
            } else {
                fixture.surface().mapped = false;
            }
            let _constraint = fixture.constraint(mode, Lifetime::Oneshot);
            assert!(fixture.events().is_empty(), "{mode:?}, mapped={mapped}");
            assert!(fixture.state.pointer.lock.active_constraint().is_none());
        }
    }
}

#[stilra_unit::test]
fn ordinary_lock_and_confinement_keep_their_motion_behavior() {
    for mode in MODES {
        let mut fixture = Fixture::new();
        let _constraint = fixture.constraint(mode, Lifetime::Persistent);
        assert_eq!(fixture.events(), [true]);
        let original = fixture.state.pointer.hover.position;
        fixture.state.motion(2, 300.0, 400.0);
        fixture.state.flush_motion();
        fixture.pump();
        match mode {
            Mode::Locked => {
                assert_eq!(fixture.state.pointer.hover.position, original);
                assert!(fixture.peer.probe.motions.is_empty());
            }
            Mode::Confined => assert_eq!(fixture.state.pointer.hover.position, (197.0, 197.0)),
        }
    }
}
