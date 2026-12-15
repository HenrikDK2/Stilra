//! Credential prompts share one layout for painting, editing and guest activation.
use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{
        Checkbox, CredentialDialog, DialogHeading, FormNotice, LabeledInput, Modal, TextField,
    },
};

use super::{
    Authentication, Dialog, Focus, Phase, Target, fields, layout::Geometry, mount::Prompt,
};

const HEADING: i32 = 44;
const FIRST_FIELD: i32 = Modal::INSET + HEADING + 16;
const FIELD: i32 = 52;
const GAP: i32 = 8;
const GUEST: i32 = 24;
const ACTION_GAP: i32 = 20;

impl Dialog {
    /// Replace the previous challenge without losing an edited identity. Only
    /// another prompt from this request indicates a rejected attempt.
    pub(super) fn authenticate(
        &mut self,
        request: u64,
        challenge: u64,
        prompt: Prompt,
    ) -> Option<&'static str> {
        let retry = self
            .authentication
            .as_ref()
            .is_some_and(|auth| auth.request == Some(request));
        self.discovery = None;
        self.manual = false;
        self.pointer = Default::default();
        self.scrollbar_drag = None;
        self.phase = Phase::Ready;
        let auth = if let Some(auth) = &mut self.authentication {
            auth.update(challenge, prompt);
            auth
        } else {
            self.authentication
                .insert(Authentication::new(challenge, prompt))
        };
        auth.request = Some(request);
        let focus = if auth.guest {
            Focus::Guest
        } else if auth.prompt.username() && auth.username.is_empty() {
            Focus::Username
        } else if auth.prompt.password() {
            Focus::Password
        } else {
            Focus::Open
        };
        self.focus
            .goto(focus as usize, stilra_sys::time::monotonic_ns());
        let message = retry.then_some(if auth.guest {
            "Guest access failed. Try signing in with an account."
        } else {
            "Sign-in failed. Check your user name, domain and password."
        });
        self.error = message.map(str::to_owned);
        message
    }
}

fn panel(geometry: &Geometry) -> CredentialDialog {
    let area = geometry.modal.bounds();
    CredentialDialog::new(area, area.height)
}

impl Authentication {
    fn guest_top(&self) -> i32 {
        if self.guest {
            return FIRST_FIELD;
        }
        let count = self.fields().count() as i32;
        FIRST_FIELD
            + count * FIELD
            + (count - 1).max(0) * GAP
            + if count > 0 && self.prompt.anonymous() {
                12
            } else {
                0
            }
    }

    fn guest_row(&self, geometry: &Geometry) -> Rect {
        panel(geometry).row(self.guest_top(), GUEST)
    }

    /// Keep a 32px target around the compact checkbox without pushing down the footer.
    pub(super) fn guest_area(&self, geometry: &Geometry) -> Rect {
        panel(geometry).row(self.guest_top() - 4, GUEST + 8)
    }

    fn body_bottom(&self) -> i32 {
        self.guest_top() + if self.prompt.anonymous() { GUEST } else { 0 }
    }
}

pub(super) fn height(dialog: &Dialog) -> i32 {
    let auth = dialog.authentication.as_ref().expect("network sign-in");
    let feedback = if dialog.error.is_some() {
        Modal::BODY_LINE
    } else {
        0
    };
    auth.body_bottom() + feedback + ACTION_GAP + Modal::ACTIONS + Modal::INSET
}

pub(super) fn field(geometry: &Geometry, index: usize, focus: Focus) -> LabeledInput<'static> {
    let top = FIRST_FIELD + index as i32 * (FIELD + GAP);
    LabeledInput::new(panel(geometry).row(top, FIELD), fields::label(focus))
}

pub(super) fn paint(brush: &mut Brush, geometry: &Geometry, dialog: &Dialog) {
    let auth = dialog.authentication.as_ref().expect("network sign-in");
    let title = dialog.authentication_title();
    let destination = if dialog.location.is_share() {
        format!("Shared folder · {}", dialog.location.label())
    } else {
        "Browse shared folders on this server.".into()
    };
    let panel = panel(geometry);
    panel.paint(brush);
    DialogHeading::new(IconKind::Lock, &title, &destination)
        .paint(brush, panel.row(Modal::INSET, HEADING));

    if !auth.guest {
        for (index, focus) in auth.fields().enumerate() {
            let field = field(geometry, index, focus);
            let focused = dialog.focus() == focus && dialog.enabled(focus);
            match focus {
                Focus::Username => field.paint_text(brush, &auth.username, focused),
                Focus::Domain => field.paint_text(brush, &auth.domain, focused),
                Focus::Password => {
                    field.paint_label(brush);
                    TextField::authentication(field.input(), false)
                        .placeholder("")
                        .error(dialog.error.is_some())
                        .paint(brush, &auth.password, focused);
                }
                _ => {}
            }
        }
    }
    if auth.prompt.anonymous() {
        Checkbox::new(auth.guest_row(geometry), auth.guest)
            .label("Connect as guest")
            .pointer_tint(dialog.pointer.amount(Target::Guest, dialog.sample))
            .paint(
                brush,
                State {
                    disabled: !dialog.enabled(Focus::Guest),
                    focus: dialog.focus.amount(Focus::Guest as usize, dialog.sample) > 0.,
                    ..State::default()
                },
            );
    }
    if let Some(error) = dialog.error.as_deref() {
        FormNotice::Error(error)
            .paint(brush, panel.row(auth.body_bottom() + GAP, Modal::BODY_LINE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::network::tests::{listing, prompt};

    #[test]
    fn sign_in_controls_use_drawn_positions_and_leave_the_footer_clear() {
        for area in [Rect::new(0, 0, 640, 420), Rect::new(0, 0, 960, 720)] {
            for flags in [1, 3, 7, 17, 23] {
                let mut network = listing(42, "smb://studio.local/Projects");
                let dialog = network.dialog.as_mut().unwrap();
                dialog.authenticate(42, 1, Prompt::new(flags, "alex".into(), "WORKGROUP".into()));
                dialog.error = Some("Sign-in failed.".into());
                let dialog = network.dialog.as_ref().unwrap();
                let geometry = Geometry::for_dialog(area, dialog);
                let auth = dialog.authentication.as_ref().unwrap();
                let mut bottom = geometry.modal.bounds().y;
                for (i, focus) in auth.fields().enumerate() {
                    let rect = field(&geometry, i, focus).input();
                    assert!(rect.y > bottom);
                    assert!(network.field_at(&geometry, rect.x, rect.y) == Some(focus));
                    assert!(network.field_at(&geometry, rect.x, rect.y - 1).is_none());
                    bottom = rect.bottom();
                }
                if auth.prompt.anonymous() {
                    let guest = auth.guest_row(&geometry);
                    assert_eq!(guest.y - bottom, 12);
                    bottom = guest.bottom();
                }
                let error = panel(&geometry).row(auth.body_bottom() + GAP, Modal::BODY_LINE);
                assert_eq!(error.y - bottom, 8);
                assert_eq!(geometry.actions[0].y - error.bottom(), 12);
                assert!(geometry.modal.bounds().bottom() <= area.bottom() - 16);
            }
        }
    }

    #[test]
    fn guest_retry_never_focuses_or_hits_hidden_fields() {
        let mut network = listing(42, "smb://studio.local/Projects");
        let dialog = network.dialog.as_mut().unwrap();
        dialog.manual = true;
        assert!(dialog.authenticate(42, 1, prompt()).is_none());
        assert!(!dialog.manual);
        assert!(dialog.focus() == Focus::Password);
        assert_eq!(height(dialog), 368);
        dialog.authentication.as_mut().unwrap().guest = true;
        assert_eq!(height(dialog), 184);
        let message = dialog.authenticate(42, 2, prompt()).unwrap();
        assert_eq!(dialog.error.as_deref(), Some(message));
        assert!(message.contains("Guest"));
        assert!(dialog.focus() == Focus::Guest);
        let geometry = Geometry::for_dialog(Rect::new(0, 0, 640, 420), dialog);
        let guest = dialog
            .authentication
            .as_ref()
            .unwrap()
            .guest_area(&geometry);
        assert_eq!(guest.height, 32);
        assert_eq!(
            guest.center().1,
            geometry.modal.bounds().y + FIRST_FIELD + GUEST / 2
        );
        assert_eq!(geometry.actions[0].y - guest.bottom(), 36);
        let (x, y) = guest.center();
        assert!(dialog.target(&geometry, x, y) == Some(Target::Guest));
        assert!(dialog.target(&geometry, x, guest.y) == Some(Target::Guest));
        assert!(dialog.target(&geometry, x, guest.bottom() - 1) == Some(Target::Guest));
        assert!(dialog.target(&geometry, x, guest.bottom()).is_none());
        dialog.phase = Phase::Connecting;
        assert!(dialog.target(&geometry, x, y).is_none());
        assert!(network.field_at(&geometry, x, y).is_none());
        assert!(network.credential().is_none());
    }
}
