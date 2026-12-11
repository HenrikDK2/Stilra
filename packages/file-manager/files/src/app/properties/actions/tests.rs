use std::path::PathBuf;

use stilra_app::ui::{Rect, interact::PointerHit, widgets::DialogFrame};

use super::{Action, State, Target};

fn frame() -> DialogFrame {
    DialogFrame::new(Rect::new(0, 0, 568, 648)).with_header(76)
}

#[test]
fn close_button_closes_even_while_editing() {
    let mut state = State::new(vec![PathBuf::from("/tmp/a")]);
    let close = frame().close();
    let (x, y) = (close.x + close.width / 2, close.y + close.height / 2);
    assert!(matches!(
        state.hit(frame(), x, y),
        PointerHit::Action(Target::Close)
    ));

    state.work.editing = true;
    assert!(matches!(state.click(frame(), x, y), Some(Action::Close)));
}

#[test]
fn title_strip_moves_window() {
    let mut state = State::new(vec![PathBuf::from("/tmp/a")]);
    assert!(matches!(state.click(frame(), 120, 20), Some(Action::Move)));
    assert!(state.click(frame(), 120, frame().tabs().y + 60).is_none());
}
