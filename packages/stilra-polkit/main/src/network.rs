mod plain;
mod view;

pub(crate) use plain::Choice;
use plain::{Action, EmptyPolicy};
use std::{cell::RefCell, io, ops::ControlFlow, os::fd::AsFd};
use stilra_app::{
    overlay::{ActiveField, Input, Overlay},
    text_field::{self, Credential},
};

use stilra_network::secret_agent::{Prompt, SecretAgent};
use stilra_sys::event::SignalWatch;
use stilra_ui::{IconKind, Rect, TextEdit};
use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

const FIELD_HEIGHT: i32 = 62;

struct SecretField {
    label: String,
    echo: bool,
    value: TextEdit<Credential>,
}

pub(crate) struct Dialog {
    title: &'static str,
    submit: String,
    reserve_error: bool,
    empty_policy: EmptyPolicy,
    connection: String,
    challenge: Option<String>,
    icon: IconKind,
    identity: Option<TextEdit<Credential>>,
    identity_label: &'static str,
    fields: Vec<SecretField>,
    remember: Option<bool>,
    busy: bool,
    error: Option<&'static str>,
    action: Action,
    dirty: bool,
    focus: usize,
    controls: RefCell<Vec<Rect>>,
}

impl Dialog {
    fn new(prompt: Prompt<'_>) -> Self {
        let fields: Vec<_> = prompt
            .fields()
            .map(|(label, echo)| SecretField {
                label: label.into(),
                echo,
                value: Credential::field(2048),
            })
            .collect();

        let (title, icon, identity_label) = match prompt.setting {
            "vpn" if prompt.certificate_only() => {
                ("Unlock VPN certificate", IconKind::Vpn, "Username")
            }
            "vpn" => ("Connect to VPN", IconKind::Vpn, "Username"),
            "802-1x" => ("Connect to enterprise Wi-Fi", IconKind::Wifi(3), "Identity"),
            _ => ("Connect to Wi-Fi", IconKind::Wifi(3), "Identity"),
        };

        let can_remember = prompt.can_remember();
        let control_count =
            fields.len() + usize::from(prompt.identity.is_some()) + usize::from(can_remember) + 2;

        Self {
            title,
            submit: "Connect".into(),
            reserve_error: false,
            empty_policy: EmptyPolicy::RequireNonEmpty,
            connection: prompt.connection.into(),
            challenge: prompt.challenge.map(str::to_owned),
            icon,
            identity: prompt.identity.map(|value| {
                let mut edit = Credential::field(2048);
                edit.replace(value);
                edit
            }),
            identity_label,
            fields,
            remember: can_remember.then_some(true),
            busy: prompt.busy,
            error: prompt.error,
            action: Action::Edit,
            dirty: true,
            focus: 0,
            controls: RefCell::new(vec![Rect::default(); control_count]),
        }
    }

    fn edit_count(&self) -> usize {
        self.fields.len() + usize::from(self.identity.is_some())
    }

    fn focused_edit(&mut self) -> Option<(&mut TextEdit<Credential>, bool)> {
        let identities = usize::from(self.identity.is_some());

        if self.focus < identities {
            return self.identity.as_mut().map(|edit| (edit, true));
        }

        let field = self.fields.get_mut(self.focus - identities)?;

        Some((&mut field.value, field.echo))
    }

    fn set_focus(&mut self, next: usize) {
        if self.focus != next {
            if let Some((edit, _)) = self.focused_edit() {
                edit.stop_caret();
            }

            self.focus = next;
            self.dirty = true;
        }
    }

    fn overlay_field(&mut self, event: Option<Input>) -> Option<ActiveField<'_>> {
        let editing = !self.busy && self.action == Action::Edit;

        if editing
            && let Some(Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            })) = event
        {
            let hit = self
                .controls
                .borrow()
                .iter()
                .take(self.edit_count())
                .position(|rect| rect.contains(x as i32, y as i32));
            if let Some(index) = hit {
                self.set_focus(index);
            }
        }

        self.focused_edit()
            .map(|(edit, echo)| ActiveField::new(edit).editing(editing).allow_export(echo))
    }

    fn cancel_index(&self) -> usize {
        self.edit_count() + usize::from(self.remember.is_some())
    }

    fn activate(&mut self, enter: bool) {
        let cancel = self.cancel_index();

        if self.focus == cancel {
            self.action = Action::Cancel;
            return;
        }

        if self.busy {
            return;
        }

        if self.focus == self.edit_count()
            && let Some(remember) = &mut self.remember
        {
            *remember = !*remember;
            self.dirty = true;
        } else if (enter || self.focus > cancel) && self.complete() {
            self.action = Action::Submit;
        }
    }

    fn input(&mut self, input: Input) {
        if self.action != Action::Edit {
            return;
        }

        match input {
            Input::Key(key) => match key.key {
                1 => self.action = Action::Cancel,
                15 => {
                    let count = self.cancel_index() + 2;
                    self.set_focus(
                        (self.focus + if key.mods.shift() { count - 1 } else { 1 }) % count,
                    );
                }
                28 | 96 if !key.repeated => self.activate(true),
                57 if self.remember.is_some()
                    && self.focus == self.edit_count()
                    && !key.repeated =>
                {
                    self.activate(false);
                }

                _ if !self.busy && self.focus < self.edit_count() => self.edit(key),
                _ => {}
            },
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                let hit = self
                    .controls
                    .borrow()
                    .iter()
                    .position(|rect| rect.contains(x as i32, y as i32));

                if let Some(index) = hit {
                    self.set_focus(index);
                    self.activate(false);
                }
            }
            _ => {}
        }
    }

    fn edit(&mut self, key: stilra_wlclient::KeyEvent) {
        if let Some((edit, _)) = self.focused_edit()
            && text_field::key(edit, key)
        {
            self.dirty = true;
        }
    }
}

fn show(agent: &mut SecretAgent, id: u64, mut dialog: Dialog, vpn: bool) -> io::Result<bool> {
    let readiness = agent.as_fd().try_clone_to_owned()?;
    let mut event: io::Result<bool> = Ok(true);
    let menu = Overlay::dialog("stilra-network-secret", dialog.size());

    let menu = if vpn {
        menu.movable(dialog.title, Dialog::heading(dialog.size()))
    } else {
        menu
    };
    let result = menu.wake_on(readiness.as_fd()).run_edit(
        &mut dialog,
        |size| size,
        (
            |dialog: &mut Dialog, input, _| dialog.input(input),
            Dialog::hit,
        ),
        |dialog| {
            event = (|| {
                if !agent.dispatch(false)? {
                    return Ok(false);
                }

                let action = std::mem::replace(&mut dialog.action, Action::Edit);

                if agent.prompt().is_none_or(|prompt| prompt.id != id) {
                    return Ok(true);
                }

                match action {
                    Action::Submit => {
                        let answers: Vec<_> = dialog
                            .fields
                            .iter()
                            .map(|field| field.value.value())
                            .collect();
                        agent.answer(
                            dialog.identity.as_ref().map(TextEdit::value),
                            &answers,
                            dialog.remember.unwrap_or(false),
                        )?;
                    }
                    Action::Cancel => agent.cancel_prompt()?,
                    Action::Edit => {}
                }

                Ok(true)
            })();

            if let Ok(true) = event
                && let Some(prompt) = agent.prompt().filter(|prompt| prompt.id == id)
            {
                dialog.dirty |= dialog.busy != prompt.busy || dialog.error != prompt.error;
                dialog.busy = prompt.busy;
                dialog.error = prompt.error;
                return ControlFlow::Continue(std::mem::take(&mut dialog.dirty));
            }

            ControlFlow::Break(())
        },
        (
            |dialog, brush, size, focused, pointer| dialog.paint(brush, *size, focused, pointer),
            Dialog::overlay_field,
        ),
    );

    if !event? {
        return Ok(false);
    }

    if agent.prompt().is_some_and(|prompt| prompt.id == id) {
        agent.cancel_prompt()?;
    }

    // An overlay failure cancels only this prompt; the agent stays registered.
    if let Err(error) = result {
        stilra_log::warn!("polkit", "network secret dialog unavailable: {error}");
    }

    Ok(true)
}

pub fn run() -> io::Result<()> {
    stilra_sys::secret::disable_dumps()?;
    let signals = SignalWatch::shutdown_only()?;

    let mut agent = match SecretAgent::connect(crate::keyring::network_exchange) {
        Ok(agent) => agent,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Ok(());
        }

        Err(error) => return Err(error),
    };

    agent.watch_stop(signals.as_fd())?;
    // Keyring unlock prompts share this session's lifetime; dropping the child closes its pipe.
    let _keyring = crate::keyring::spawn();

    if std::env::args().any(|arg| arg == "--watch-parent") {
        agent.watch_stop(io::stdin().as_fd())?;
    }

    loop {
        if let Some(prompt) = agent.prompt() {
            let (id, vpn) = (prompt.id, prompt.setting == "vpn");
            let dialog = Dialog::new(prompt);

            if !show(&mut agent, id, dialog, vpn)? {
                break;
            }
        } else if !agent.dispatch(true)? {
            break;
        }
    }

    Ok(())
}
