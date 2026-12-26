use crate::app::{App, Filter, Input, List};
use stilra_app::wl::{BUTTON_LEFT, PointerEvent};

impl Input {
    pub(in crate::app) fn leave_sidebar(&mut self) -> bool {
        self.sidebar_action = false;
        std::mem::take(&mut self.sidebar_focused)
    }

    fn begin_filter(&mut self, filter: &mut Filter, list: &List) -> bool {
        let repaint = self.leave_sidebar();
        filter.begin(list);
        repaint
    }

    pub(super) fn grip_motion(&mut self, event: PointerEvent) -> Option<f64> {
        let offset = self.sidebar_drag?;
        match event {
            PointerEvent::Move { x, .. } => Some(x + offset),
            PointerEvent::Leave => {
                self.release_grip();
                None
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: false,
                x,
                ..
            } => {
                self.release_grip();
                Some(x + offset)
            }
            _ => None,
        }
    }

    pub(in crate::app) fn release_grip(&mut self) {
        self.sidebar_drag = None;
    }
}

impl App {
    pub(super) fn begin_filter(&mut self) {
        if self.input.begin_filter(&mut self.filter, &self.list) {
            self.damage.add(self.layout.sidebar);
        }
    }
}

#[test]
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
