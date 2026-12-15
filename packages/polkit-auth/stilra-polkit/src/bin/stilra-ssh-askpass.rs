use std::{cell::Cell, fs::File, io::Write, ops::ControlFlow, os::fd::AsFd, process::ExitCode};
use stilra_app::{
    Size,
    overlay::{ActiveField, Input, Overlay},
    text_field::{self, Credential},
};

use stilra_ui::{
    IconKind, Rect,
    interact::PointerHit,
    text::Style,
    widgets::{CredentialDialog, DialogActions, DialogHeading, LabeledInput, Modal},
};

use stilra_wlclient::{BUTTON_LEFT, PointerEvent};

struct Dialog {
    field: stilra_ui::TextEdit<Credential>,
    focus: usize,
    confirm: bool,
    done: Option<bool>,
    dirty: bool,
    controls: Cell<[Rect; 3]>,
}

impl Dialog {
    fn new(confirm: bool) -> Self {
        Self {
            field: Credential::field(2048),
            focus: usize::from(confirm),
            confirm,
            done: None,
            dirty: true,
            controls: Cell::new([Rect::default(); 3]),
        }
    }

    fn control_at(&self, x: f64, y: f64) -> Option<usize> {
        self.controls
            .get()
            .iter()
            .position(|rect| rect.contains(x as i32, y as i32))
    }

    fn input(&mut self, event: Input) {
        if self.done.is_some() {
            return;
        }

        self.dirty = true;

        match event {
            Input::Key(key) => match key.key {
                1 => self.done = Some(false),
                15 => {
                    let first = usize::from(self.confirm);
                    let count = 3 - first;
                    let step = if key.mods.shift() { count - 1 } else { 1 };
                    self.focus = first + (self.focus - first + step) % count;
                }
                28 | 96 if !key.repeated => self.done = Some(self.focus != 1),
                _ if self.focus == 0 => {
                    text_field::key(&mut self.field, key);
                }
                _ => {}
            },
            Input::Pointer(PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            }) => {
                if let Some(index) = self.control_at(x, y) {
                    self.focus = index;

                    if index > 0 {
                        self.done = Some(index == 2);
                    }
                }
            }
            _ => {}
        }
    }
}

fn run() -> Option<()> {
    stilra_sys::secret::disable_dumps().ok()?;
    let prompt = std::env::args_os().nth(1)?.into_string().ok()?;
    let host = prompt.contains("Are you sure you want to continue connecting (yes/no");
    let hint = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();

    if hint == "none" {
        return None;
    }

    let confirm = host || hint == "confirm";

    let title = if host {
        "Confirm SSH host key"
    } else if confirm {
        "Confirm SSH request"
    } else {
        "SSH authentication"
    };
    let lines: Vec<_> = prompt.lines().collect();
    // Reserve extra rows for wrapping long hostnames and fingerprints.
    let rows = lines.iter().map(|line| 1 + line.len() / 64).sum::<usize>();

    if rows > 20 {
        return None;
    }

    let height = 144 + rows as u32 * 24 + if confirm { 0 } else { 64 };
    let mut model = Dialog::new(confirm);

    Overlay::dialog("stilra-ssh-askpass", Size::new(640, height))
        .run_edit(
            &mut model,
            |size| size,
            (
                |dialog, event, _| dialog.input(event),
                |dialog, _, x, y| match dialog.control_at(x, y) {
                    Some(0) => PointerHit::Text,
                    Some(index) => PointerHit::Action(index),
                    None => PointerHit::None,
                },
            ),
            |dialog| {
                if dialog.done.is_some() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(std::mem::take(&mut dialog.dirty))
                }
            },
            (
                |dialog, brush, size: &Size, focused, pointer| {
                    let width = size.width as i32;
                    let height = size.height as i32;
                    let panel = CredentialDialog::new(Rect::new(0, 0, width, height), height);
                    let inset = Modal::INSET;
                    let row = |y, h| panel.row(y, h);
                    panel.paint(brush);
                    DialogHeading::new(IconKind::Lock, title, "").paint(brush, row(inset, 44));
                    let mut top = 72;
                    let style = Style::new(13, 500);

                    for line in &lines {
                        for text in brush.text.wrap(line, style, width - 2 * inset, 20).to_vec() {
                            brush.label_left(&text, style, row(top, 20), brush.theme.text2);
                            top += 20;
                        }
                    }

                    let mut input = Rect::default();

                    if !confirm {
                        let control = LabeledInput::new(row(height - 128, 56), "Secret");
                        control.paint_secret(
                            brush,
                            &dialog.field,
                            false,
                            false,
                            focused && dialog.focus == 0,
                        );
                        input = control.input();
                    }

                    let [cancel, submit] =
                        DialogActions::new(if confirm { "Confirm" } else { "Submit" })
                            .focus(dialog.focus.checked_sub(1))
                            .pointer_tint([pointer.amount(1), pointer.amount(2)])
                            .paint(brush, row(height - 56, Modal::ACTIONS));
                    dialog.controls.set([input, cancel, submit]);
                },
                |dialog, _| {
                    (!confirm)
                        .then_some(ActiveField::new(&mut dialog.field).editing(dialog.focus == 0))
                },
            ),
        )
        .ok()?;
    if model.done != Some(true) {
        return None;
    }

    // Write directly to OpenSSH's descriptor without buffering the secret in Stdout.
    let mut output = File::from(std::io::stdout().as_fd().try_clone_to_owned().ok()?);

    if confirm {
        output.write_all(b"yes\n").ok()
    } else {
        model
            .field
            .consume(|field| field.input().submit(&mut output))
            .ok()
    }
}

fn main() -> ExitCode {
    if run().is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
