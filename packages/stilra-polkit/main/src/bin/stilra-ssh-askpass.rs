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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Secret,
    Confirm,
    Notice,
}

fn classify_prompt(prompt: &str, hint: &str) -> (Mode, &'static str) {
    if hint == "none" {
        return (Mode::Notice, "SSH security key");
    }

    let host = prompt.contains("Are you sure you want to continue connecting (yes/no");
    if host {
        (Mode::Confirm, "Confirm SSH host key")
    } else if hint == "confirm" {
        (Mode::Confirm, "Confirm SSH request")
    } else {
        (Mode::Secret, "SSH authentication")
    }
}

fn prompt_rows(lines: &[&str]) -> Option<usize> {
    let rows = lines
        .iter()
        .map(|line| 1 + line.chars().count() / 48)
        .sum::<usize>();
    (rows <= 20).then_some(rows)
}

struct Dialog {
    field: stilra_ui::TextEdit<Credential>,
    focus: usize,
    mode: Mode,
    done: Option<bool>,
    dirty: bool,
    controls: Cell<[Rect; 3]>,
}

impl Dialog {
    fn new(mode: Mode) -> Self {
        Self {
            field: Credential::field(2048),
            focus: usize::from(mode != Mode::Secret),
            mode,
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

        if self.mode == Mode::Notice {
            if let Input::Key(key) = event
                && matches!(key.key, 1 | 28 | 96)
                && !key.repeated
            {
                self.done = Some(true);
            }
            return;
        }

        match event {
            Input::Key(key) => match key.key {
                1 => self.done = Some(false),
                15 => {
                    let first = usize::from(self.mode == Mode::Confirm);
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
    let hint = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    let (mode, title) = classify_prompt(&prompt, &hint);

    let lines: Vec<_> = prompt.lines().collect();
    // Reserve extra rows for wrapping long hostnames and fingerprints.
    let rows = prompt_rows(&lines)?;

    let extra = match mode {
        Mode::Secret => 64,
        Mode::Confirm => 0,
        Mode::Notice => 0,
    };
    let height = if mode == Mode::Notice {
        96 + rows as u32 * 24
    } else {
        144 + rows as u32 * 24 + extra
    };
    let mut model = Dialog::new(mode);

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
                    let body_bottom = match dialog.mode {
                        Mode::Secret => height - 136,
                        Mode::Confirm => height - 64,
                        Mode::Notice => height - inset,
                    };

                    for line in &lines {
                        let remaining = ((body_bottom - top) / 20).max(0) as usize;
                        if remaining == 0 {
                            break;
                        }
                        for text in brush
                            .text
                            .wrap(line, style, width - 2 * inset, remaining)
                            .to_vec()
                        {
                            brush.label_left(&text, style, row(top, 20), brush.theme.text2);
                            top += 20;
                        }
                    }

                    let mut input = Rect::default();

                    if dialog.mode == Mode::Secret {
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

                    if dialog.mode == Mode::Notice {
                        dialog.controls.set([Rect::default(); 3]);
                    } else {
                        let [cancel, submit] =
                            DialogActions::new(if dialog.mode == Mode::Confirm {
                                "Confirm"
                            } else {
                                "Submit"
                            })
                            .focus(dialog.focus.checked_sub(1))
                            .pointer_tint([pointer.amount(1), pointer.amount(2)])
                            .paint(brush, row(height - 56, Modal::ACTIONS));
                        dialog.controls.set([input, cancel, submit]);
                    }
                },
                |dialog, _| {
                    (dialog.mode == Mode::Secret)
                        .then_some(ActiveField::new(&mut dialog.field).editing(dialog.focus == 0))
                },
            ),
        )
        .ok()?;
    if model.done != Some(true) {
        return None;
    }

    if mode == Mode::Notice {
        return Some(());
    }

    // Write directly to OpenSSH's descriptor without buffering the secret in Stdout.
    let mut output = File::from(std::io::stdout().as_fd().try_clone_to_owned().ok()?);

    if mode == Mode::Confirm {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_prompt_accepts_fido2_none_mode() {
        assert_eq!(
            classify_prompt("Confirm user presence for key ED25519-SK", "none"),
            (Mode::Notice, "SSH security key")
        );
        assert_eq!(
            classify_prompt("Confirm use of key?", "confirm"),
            (Mode::Confirm, "Confirm SSH request")
        );
        assert_eq!(
            classify_prompt("Enter passphrase:", ""),
            (Mode::Secret, "SSH authentication")
        );
    }

    #[test]
    fn prompt_rows_bounds_excessive_prompts() {
        let ok = vec!["short line"; 5];
        assert_eq!(prompt_rows(&ok), Some(5));
        let too_many = vec!["short line"; 25];
        assert_eq!(prompt_rows(&too_many), None);
    }
}
