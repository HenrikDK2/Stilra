use crate::view;
use std::{cell::Cell, io, ops::ControlFlow, os::fd::AsFd};
use stilra_app::{
    Size,
    overlay::{Input, Overlay},
};

use stilra_network::secret_agent::{Prompt, SecretAgent};
use stilra_sys::{event::SignalWatch, secret::SecretInput};
use stilra_ui::{
    Brush, Rect,
    text::Style,
    widgets::{DialogCard, PasswordField},
};

use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

const CARD_SIZE: Size = Size::new(view::WIDTH, 160);

enum Action {
    Edit,
    Submit,
    Cancel,
}

struct Dialog {
    title: String,
    field: String,
    echo: bool,
    answer: SecretInput,
    action: Action,
    dirty: bool,
    focus: usize,
    controls: Cell<[Rect; 3]>,
}

impl Dialog {
    fn new(prompt: Prompt<'_>) -> Self {
        Self {
            title: format!("Connect to {}", prompt.connection),
            field: match (prompt.field, prompt.challenge) {
                ("challenge-response", Some(text)) => text.to_owned(),
                ("challenge-response", None) => "Challenge response".into(),
                ("password" | "psk", _) => "Password".into(),
                ("cert-pass" | "private-key-password", _) => "Private key password".into(),
                ("pin", _) => "PIN".into(),
                (key, _) => key.replace(['-', '_'], " "),
            },
            echo: prompt.echo,
            answer: SecretInput::new(2048),
            action: Action::Edit,
            dirty: true,
            focus: 0,
            controls: Cell::new([Rect::default(); 3]),
        }
    }

    fn activate(&mut self) {
        self.action = match self.focus {
            1 => Action::Cancel,
            _ if !self.answer.is_empty() => Action::Submit,
            _ => Action::Edit,
        };
    }

    fn input(&mut self, input: Input) {
        if !matches!(self.action, Action::Edit) {
            return;
        }

        match input {
            Input::Key(key) => match key.key {
                1 => self.action = Action::Cancel,
                15 => {
                    self.focus = (self.focus + if key.mods.shift() { 2 } else { 1 }) % 3;
                    self.dirty = true;
                }
                28 | 96 if !key.repeated => self.activate(),
                14 if self.focus == 0 => {
                    self.answer.pop();
                    self.dirty = true;
                }
                _ if self.focus == 0 => {
                    if let Some(ch) = key.text {
                        self.dirty |= self.answer.push(ch);
                    }
                }
                _ => {}
            },
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                if let Some(index) = self
                    .controls
                    .get()
                    .iter()
                    .position(|rect| rect.contains(x as i32, y as i32))
                {
                    self.focus = index;
                    self.dirty = true;

                    if index != 0 {
                        self.activate();
                    }
                }
            }
            _ => {}
        }
    }

    fn paint(&self, brush: &mut Brush, size: Size) {
        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
        let panel = DialogCard::within(area, area.height);
        let bounds = panel.bounds();
        let row = |top, height| {
            Rect::new(
                bounds.x + 20,
                bounds.y + top,
                (bounds.width - 40).max(0),
                height,
            )
        };

        panel.paint_bordered(brush);
        brush.label_left(
            &self.title,
            Style::new(17, 600),
            row(16, 24),
            brush.theme.text1,
        );
        brush.label_left(
            &self.field,
            Style::new(13, 500),
            row(44, 20),
            brush.theme.text2,
        );
        let field = row(66, 36);
        PasswordField::paint_reply(
            brush,
            field,
            self.answer.text(),
            self.echo,
            false,
            self.focus == 0,
        );
        let [cancel, submit] =
            view::paint_buttons(brush, row(112, 36), "Connect", !self.answer.is_empty());
        let controls = [field, cancel, submit];

        if self.focus != 0 {
            brush
                .painter
                .ring(controls[self.focus], 8, 1, brush.theme.focus);
        }

        self.controls.set(controls);
    }
}

fn show(agent: &mut SecretAgent, id: u64, mut dialog: Dialog) -> io::Result<bool> {
    let readiness = agent.as_fd().try_clone_to_owned()?;
    let mut event = Ok(true);
    let result = Overlay::dialog("stilra-network-secret", CARD_SIZE)
        .wake_on(readiness.as_fd())
        .run(
            &mut dialog,
            |size| size,
            |dialog, input, _| dialog.input(input),
            |dialog| {
                event = agent.dispatch(false);

                if matches!(event, Ok(true))
                    && agent.prompt().is_some_and(|prompt| prompt.id == id)
                    && matches!(dialog.action, Action::Edit)
                {
                    ControlFlow::Continue(std::mem::take(&mut dialog.dirty))
                } else {
                    ControlFlow::Break(())
                }
            },
            |dialog, brush, size| dialog.paint(brush, *size),
        );
    if !event? {
        return Ok(false);
    }

    if agent.prompt().is_some_and(|prompt| prompt.id == id) {
        let answer = (result.is_ok() && matches!(dialog.action, Action::Submit))
            .then(|| dialog.answer.text());
        agent.answer(answer)?;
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
