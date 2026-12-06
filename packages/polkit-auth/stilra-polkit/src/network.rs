mod view;

use crate::view as polkit_view;
use std::{cell::RefCell, io, ops::ControlFlow, os::fd::AsFd};
use stilra_app::{
    Size,
    overlay::{Input, Overlay},
};

use stilra_network::secret_agent::{Prompt, SecretAgent};
use stilra_sys::{event::SignalWatch, secret::SecretInput};
use stilra_ui::{IconKind, Rect, TextEdit};
use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

const FIELD_HEIGHT: i32 = 62;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Edit,
    Submit,
    Cancel,
}

struct SecretField {
    label: String,
    echo: bool,
    value: SecretInput,
}

struct Dialog {
    title: &'static str,
    connection: String,
    challenge: Option<String>,
    icon: IconKind,
    identity: Option<TextEdit>,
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
                value: SecretInput::new(2048),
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
            connection: prompt.connection.into(),
            challenge: prompt.challenge.map(str::to_owned),
            icon,
            identity: prompt.identity.map(|value| {
                let mut edit = TextEdit::new(value.into(), 0);
                edit.end();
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

    fn cancel_index(&self) -> usize {
        self.edit_count() + usize::from(self.remember.is_some())
    }

    fn size(&self) -> Size {
        let height = 152
            + FIELD_HEIGHT * self.edit_count() as i32
            + 48 * i32::from(self.challenge.is_some())
            + 32 * i32::from(self.remember.is_some());

        Size::new(polkit_view::WIDTH, height as u32)
    }

    fn complete(&self) -> bool {
        self.identity
            .as_ref()
            .is_none_or(|edit| !edit.value().is_empty())
            && self.fields.iter().all(|field| !field.value.is_empty())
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
                    self.focus =
                        (self.focus + if key.mods.shift() { count - 1 } else { 1 }) % count;
                    self.dirty = true;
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
                    self.focus = index;
                    self.dirty = true;
                    self.activate(false);
                }
            }
            _ => {}
        }
    }

    fn edit(&mut self, key: stilra_wlclient::KeyEvent) {
        if self.focus == 0
            && let Some(edit) = &mut self.identity
        {
            match key.key {
                30 if key.mods.ctrl() => edit.select_all(),
                14 => edit.backspace(),
                102 => edit.home(),
                105 => edit.left(),
                106 => edit.right(),
                107 => edit.end(),
                _ => {
                    if let Some(character) = key.text.filter(|c| !c.is_control())
                        && edit.value().len() + character.len_utf8() <= 2048
                    {
                        edit.insert(character);
                    }
                }
            }
        } else {
            let field = &mut self.fields[self.focus - usize::from(self.identity.is_some())];

            if key.key == 14 {
                field.value.pop();
            } else if let Some(character) = key.text {
                field.value.push(character);
            }
        }

        self.dirty = true;
    }
}

fn show(agent: &mut SecretAgent, id: u64, mut dialog: Dialog) -> io::Result<bool> {
    let readiness = agent.as_fd().try_clone_to_owned()?;
    let mut event: io::Result<bool> = Ok(true);
    let result = Overlay::dialog("stilra-network-secret", dialog.size())
        .wake_on(readiness.as_fd())
        .run(
            &mut dialog,
            |size| size,
            |dialog, input, _| dialog.input(input),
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
                                .map(|field| field.value.text())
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
            |dialog, brush, size| dialog.paint(brush, *size),
        );

    if !event? {
        return Ok(false);
    }

    if agent.prompt().is_some_and(|prompt| prompt.id == id) {
        agent.cancel_prompt()?;
    }

    Ok(result.is_ok())
}

pub fn run() -> io::Result<()> {
    stilra_sys::secret::disable_dumps()?;
    let signals = SignalWatch::shutdown_only()?;

    let mut agent = match SecretAgent::connect() {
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

    if std::env::args().nth(1).as_deref() == Some("--watch-parent") {
        agent.watch_stop(io::stdin().as_fd())?;
    }

    loop {
        if let Some(prompt) = agent.prompt() {
            let id = prompt.id;
            let dialog = Dialog::new(prompt);

            if !show(&mut agent, id, dialog)? {
                break;
            }
        } else if !agent.dispatch(true)? {
            break;
        }
    }

    Ok(())
}
