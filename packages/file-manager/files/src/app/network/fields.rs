use stilra_app::{
    text_field::{self, Credential},
    ui::{Rect, Scale, Text, TextEdit, widgets::LabeledInput},
    wl::PointerEvent,
};
use stilra_sys::{secret::SecretInput, time::monotonic_ns};

use super::{
    Focus, Network,
    layout::Geometry,
    mount::{Answer, Prompt},
};

const PASSWORD_CAPACITY: usize = 4096;

pub(super) struct Authentication {
    pub request: Option<u64>,
    pub challenge: Option<u64>,
    pub prompt: Prompt,
    pub username: TextEdit,
    pub domain: TextEdit,
    pub password: TextEdit<Credential>,
    pub guest: bool,
}

impl Authentication {
    pub fn new(challenge: u64, prompt: Prompt) -> Self {
        let mut auth = Self {
            request: None,
            challenge: Some(challenge),
            username: TextEdit::new(prompt.default_user.clone(), 0),
            domain: TextEdit::new(prompt.default_domain.clone(), 0),
            password: Credential::field(PASSWORD_CAPACITY),
            guest: false,
            prompt,
        };
        auth.username.end();
        auth.domain.end();
        auth
    }

    pub fn update(&mut self, challenge: u64, prompt: Prompt) {
        self.challenge = Some(challenge);
        self.guest &= prompt.anonymous();
        self.prompt = prompt;
        self.password = Credential::field(PASSWORD_CAPACITY);
    }

    pub fn fields(&self) -> impl Iterator<Item = Focus> + '_ {
        [Focus::Username, Focus::Domain, Focus::Password]
            .into_iter()
            .filter(|field| match field {
                Focus::Username => self.prompt.username(),
                Focus::Domain => self.prompt.domain(),
                Focus::Password => self.prompt.password(),
                _ => false,
            })
    }

    pub fn take_answer(&mut self) -> Answer {
        let mut password =
            std::mem::replace(&mut self.password, Credential::field(PASSWORD_CAPACITY));

        if self.guest && self.prompt.anonymous() {
            return Answer::Anonymous;
        }

        Answer::Credentials {
            username: self.username.value().to_owned(),
            domain: self.domain.value().to_owned(),
            password: password
                .consume(|field| std::mem::replace(field.input(), SecretInput::new(0))),
        }
    }
}

pub(super) fn label(focus: Focus) -> &'static str {
    match focus {
        Focus::Username => "User name",
        Focus::Domain => "Domain",
        Focus::Password => "Password",
        _ => "Server or share",
    }
}

impl Network {
    /// Only non-secret fields participate in the ordinary text clipboard.
    pub(in crate::app) fn text_edit(&mut self) -> Option<&mut TextEdit> {
        if let Some(sharing) = &mut self.sharing {
            return sharing.edit();
        }
        let dialog = self.dialog.as_mut()?;
        let focus = dialog.focus();

        if !dialog.enabled(focus) {
            return None;
        }

        match (focus, &mut dialog.authentication) {
            (Focus::Address, None) => Some(&mut dialog.address),
            (Focus::Username, Some(auth)) => Some(&mut auth.username),
            (Focus::Domain, Some(auth)) => Some(&mut auth.domain),
            _ => None,
        }
    }

    pub(super) fn credential(&mut self) -> Option<&mut TextEdit<Credential>> {
        let dialog = self.dialog.as_mut()?;

        if dialog.focus() != Focus::Password || !dialog.enabled(Focus::Password) {
            return None;
        }

        Some(&mut dialog.authentication.as_mut()?.password)
    }

    pub(super) fn field_at(&self, geometry: &Geometry, x: i32, y: i32) -> Option<Focus> {
        let dialog = self.dialog.as_ref()?;

        if let Some(auth) = &dialog.authentication {
            auth.fields().enumerate().find_map(|(index, focus)| {
                let area = super::auth::field(geometry, index, focus).input();
                (dialog.enabled(focus) && area.contains(x, y)).then_some(focus)
            })
        } else {
            let area = LabeledInput::new(geometry.address, label(Focus::Address)).input();
            (dialog.enabled(Focus::Address) && area.contains(x, y)).then_some(Focus::Address)
        }
    }

    pub(super) fn field_pointer(&mut self, text: &mut Text, event: PointerEvent) -> bool {
        if let Some(field) = self.credential() {
            return text_field::pointer(field, text, event);
        }

        self.text_edit()
            .is_some_and(|field| text_field::pointer(field, text, event))
    }

    pub(in crate::app) fn caret_deadline(&mut self, now: u64) -> (Option<u64>, Option<Rect>) {
        if let Some(field) = self.credential() {
            return text_field::advance(field, true, now);
        }

        self.text_edit()
            .map_or((None, None), |field| text_field::advance(field, true, now))
    }

    pub(in crate::app) fn blur(&mut self) {
        if let Some(sharing) = &mut self.sharing {
            sharing.blur();
        }
        if let Some(dialog) = &mut self.dialog {
            dialog.address.stop_caret();
            dialog.focus.pointer(None, monotonic_ns());

            if let Some(auth) = &mut dialog.authentication {
                auth.username.stop_caret();
                auth.domain.stop_caret();
                auth.password.stop_caret();
            }
        }
    }

    pub(in crate::app) fn relayout(&mut self, area: Rect, text: &mut Text, scale: Scale) {
        if let Some(sharing) = &mut self.sharing {
            sharing.reset_pointer();
        }
        if let Some(dialog) = &mut self.dialog {
            dialog.pointer = Default::default();
            dialog.scrollbar_drag = None;
            if dialog.manual || dialog.authentication.is_some() {
                return;
            }
            dialog.resize(area);
            let area = Geometry::for_dialog(area, dialog).location;
            dialog
                .navigation
                .layout(&dialog.location, area, text, scale);
            if dialog.focus() == Focus::Location && !dialog.enabled(Focus::Location) {
                dialog.focus_browser(monotonic_ns());
            }
        }
    }
}
