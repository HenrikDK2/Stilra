//! A surface on each output is committed independently. Wait for the old
//! primary's backdrop frame before putting the prompt on its successor.

use super::{App, OutputId};
use stilra_wlclient::wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_callback};

#[derive(Default, Debug, PartialEq)]
pub(crate) enum SignIn {
    #[default]
    Empty,
    Visible(OutputId),
    Clearing(OutputId),
}

impl SignIn {
    pub(super) fn shown(&mut self, id: OutputId) {
        *self = Self::Visible(id);
    }

    pub(crate) fn visible(&self) -> bool {
        matches!(self, Self::Visible(_))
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

    fn cleared(&mut self, id: OutputId) -> bool {
        if *self != Self::Clearing(id) {
            return false;
        }

        *self = Self::Empty;
        true
    }
}

struct Cleared(OutputId);

impl App {
    pub(crate) fn check_handoff(&mut self) {
        if let SignIn::Clearing(id) = self.sign_in
            && self.screens.surface(id).is_none()
        {
            // An unplugged surface will never return its frame callback.
            self.sign_in = SignIn::Empty;
            self.screens.invalidate_content();
        }
    }

    pub(super) fn content_to_draw(&mut self) -> Option<OutputId> {
        self.sign_in.target(
            self.screens.content(),
            |id| self.screens.surface(id).is_some(),
            |id| {
                self.screens
                    .surface(id)
                    .expect("present surface")
                    .frame(&self.queue, Cleared(id));
            },
        )
    }
}

impl Dispatch<wl_callback::WlCallback, Cleared> for App {
    fn event(
        app: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        cleared: &Cleared,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if app.sign_in.cleared(cleared.0) {
            app.screens.invalidate_content();
        }
    }
}

#[test]
fn old_primary_must_clear_before_moving_the_prompt() {
    let mut sign_in = SignIn::Visible(1);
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
