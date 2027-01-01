use files_app_state::{App, Host};

#[cfg(test)]
use files_app_state::input::Input;
#[cfg(test)]
use files_view::{filter::Filter, list::List};
#[cfg(test)]
use stilra_app::wl::PointerEvent;

pub trait FocusLossImpl {
    fn begin_filter(&mut self);
}

impl<D: Host> FocusLossImpl for App<D> {
    fn begin_filter(&mut self) {
        if self.input.begin_filter(&mut self.filter, &self.list) {
            self.damage.add(self.layout.sidebar);
        }
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn filtering_transfers_sidebar_focus_to_list() {
    let mut input = Input::default();
    let mut filter = Filter::default();
    input.sidebar_focused = true;
    input.sidebar_action = true;
    assert!(input.begin_filter(&mut filter, &List::default()));
    filter.query.as_mut().unwrap().insert('x');
    assert!(!input.sidebar_action && !input.sidebar_focused);
    assert!(!input.begin_filter(&mut filter, &List::default()));
    assert_eq!(filter.query.unwrap().value(), "x");
}

#[test]
fn lost_focus_releases_sidebar_grip_without_button_up() {
    for pointer in [true, false] {
        let mut input = Input {
            sidebar_drag: Some(2.),
            ..Default::default()
        };
        let moved = || PointerEvent::Move { x: 20., y: 18. };
        assert_eq!(input.grip_motion(moved()), Some(22.));
        if pointer {
            assert!(input.grip_motion(PointerEvent::Leave).is_none());
        } else {
            input.release_grip();
        }

        assert!(input.grip_motion(moved()).is_none());
    }
}
