//! A keyboard action can interrupt a pointer drag before its release.

use super::{Action, Mode, Selection, Stage};
use screenshot_annotations::selection::restore;

pub(super) fn prepare_switch(
    action: Action,
    stage: Stage,
    selection: &mut Option<Selection>,
    previous: &mut Option<(Selection, Mode)>,
    mode: &mut Mode,
) {
    // The provisional crop owns the annotations while it is being dragged.
    // Reunite them with the confirmed crop before changing stage or source.
    if stage == Stage::Crop
        && matches!(action, Action::Mode(_) | Action::Tool(_))
        && let Some(current) = selection
        && let Some((old, original_mode)) = previous.take()
    {
        restore(current, old);
        *mode = original_mode;
    }

    if matches!(action, Action::Mode(_))
        && let Some(old) = selection.take().filter(|s| s.confirmed)
    {
        *previous = Some((old, *mode));
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn mode_and_tool_interruptions_preserve_both_history_stacks() {
    use crate::Tool;
    use screenshot_annotations::selection::restart;
    use stilra_ui::{Rect, Rgba};

    for action in [Action::Mode(Mode::Region), Action::Tool(Tool::Select)] {
        let bounds = Rect::new(0, 0, 100, 100);
        let crop = Rect::new(0, 0, 40, 40);
        let mut current = Selection::new(1, bounds);
        current.crop.set(crop);
        current.confirmed = true;
        for x in [5, 25] {
            current.marks.begin(Tool::Pen, (x, 5), Rgba::BLACK, 3);
            current.marks.finish(String::new());
        }

        current.marks.undo();
        let mut previous = Some((restart(&mut current, 1, bounds), Mode::Window));
        current.crop.press(80, 80);
        let mut selection = Some(current);
        let mut mode = Mode::Region;
        prepare_switch(
            action,
            Stage::Crop,
            &mut selection,
            &mut previous,
            &mut mode,
        );

        let mut restored = match action {
            Action::Mode(_) => {
                assert!(selection.is_none());
                let (old, saved_mode) = previous.unwrap();
                assert!(saved_mode == Mode::Window);
                old
            }
            Action::Tool(_) => {
                assert!(previous.is_none() && mode == Mode::Window);
                selection.unwrap()
            }
            _ => unreachable!(),
        };

        assert_eq!(restored.crop.rect(), Some(crop));
        assert!(restored.confirmed && !restored.crop.dragging());
        let marks = &mut restored.marks;
        assert!(marks.available().undo && marks.available().redo);
        assert!(marks.select((5, 5)).is_some());
        marks.redo();
        assert!(marks.select((25, 5)).is_some());
        marks.undo();
        marks.undo();
        assert!(marks.is_empty());
    }
}
