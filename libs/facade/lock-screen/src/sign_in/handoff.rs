//! A surface on each output is committed independently. Wait for the old
//! primary's backdrop frame before putting the prompt on its successor.

use stilra_app::LockViews;
use stilra_wlclient::OutputId;

/// Location of the sign-in prompt across primary output changes.
#[derive(Default, Debug, PartialEq)]
pub enum Handoff {
    #[default]
    Empty,
    Visible(OutputId),
    Clearing(OutputId),
}

impl Handoff {
    /// Record the output where the prompt was painted.
    pub fn shown(&mut self, id: OutputId) {
        *self = Self::Visible(id);
    }

    /// Whether the prompt is visible on an output.
    pub fn visible(&self) -> bool {
        matches!(self, Self::Visible(_))
    }

    /// An unplugged surface will never return its frame callback.
    pub fn check_removed<D, V>(&mut self, screens: &mut LockViews<D, V>) {
        if let Self::Clearing(id) = *self
            && screens.surface(id).is_none()
        {
            *self = Self::Empty;
            screens.invalidate_content();
        }
    }

    /// Request a frame on the outgoing surface before painting its replacement.
    pub fn content<D, V>(
        &mut self,
        screens: &LockViews<D, V>,
        clear: impl FnOnce(OutputId),
    ) -> Option<OutputId> {
        self.target(screens.content(), |id| screens.surface(id).is_some(), clear)
    }

    fn target(
        &mut self,
        primary: Option<OutputId>,
        present: impl Fn(OutputId) -> bool,
        clear: impl FnOnce(OutputId),
    ) -> Option<OutputId> {
        match *self {
            Self::Empty => primary,
            Self::Visible(id) | Self::Clearing(id) if !present(id) => {
                *self = Self::Empty;
                primary
            }
            Self::Visible(id) if Some(id) == primary => primary,
            Self::Visible(id) => {
                clear(id);
                *self = Self::Clearing(id);
                None
            }
            Self::Clearing(_) => None,
        }
    }

    /// Accept only the frame callback awaited for the outgoing surface.
    pub fn cleared(&mut self, id: OutputId) -> bool {
        if *self != Self::Clearing(id) {
            return false;
        }

        *self = Self::Empty;
        true
    }
}

#[test]
fn old_primary_must_clear_before_moving_the_prompt() {
    let mut sign_in = Handoff::Visible(1);
    let mut callbacks = vec![];
    for next in [2, 3, 2] {
        assert_eq!(
            sign_in.target(Some(next), |_| true, |id| callbacks.push(id)),
            None
        );
    }

    assert_eq!(callbacks, [1]);
    assert!(!sign_in.cleared(2));
    assert!(sign_in.cleared(1));
    assert_eq!(
        sign_in.target(Some(2), |_| true, |_| unreachable!()),
        Some(2)
    );
    sign_in.shown(2);
    assert_eq!(
        sign_in.target(Some(1), |_| false, |_| unreachable!()),
        Some(1)
    );
    assert!(!sign_in.cleared(2));
}

#[test]
fn reverse_switch_waits_for_the_old_clock_even_if_the_primary_changes_again() {
    let mut prompt = Handoff::Visible(2);
    let mut callbacks = Vec::new();
    for primary in [1, 2, 3] {
        assert_eq!(
            prompt.target(Some(primary), |_| true, |id| callbacks.push(id)),
            None
        );
    }

    assert_eq!(callbacks, [2]);
    assert!(!prompt.cleared(1));
    assert!(prompt.cleared(2));
    assert_eq!(
        prompt.target(Some(3), |_| true, |_| unreachable!()),
        Some(3)
    );

    prompt.shown(3);
    assert_eq!(
        prompt.target(Some(1), |_| true, |id| assert_eq!(id, 3)),
        None
    );
    assert_eq!(
        prompt.target(Some(1), |_| false, |_| unreachable!()),
        Some(1)
    );
    prompt.shown(1);
    assert!(!prompt.cleared(3));
    assert!(prompt.visible());
}
