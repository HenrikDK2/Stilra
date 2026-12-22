//! The replies of a sign-in conversation: what they show and what follows them.

use super::{App, Stage, auth};
use stilra_greetd::Prompt;
use stilra_lock_screen::sign_in::Control;

impl App {
    pub(super) fn received(&mut self, result: auth::Result) {
        self.client = result.client;

        match result.outcome {
            auth::Outcome::Ready => {
                let session = &self.sessions[self.session];
                self.starting_session = Some(self.session);
                stilra_log::info!(
                    "session",
                    session = session.id,
                    exec = session.command,
                    "session selected"
                );
                self.request(auth::Request::Start {
                    command: session.command.clone(),
                    desktop: session.desktop.clone(),
                });
            }
            auth::Outcome::Prompt(kind, text) if self.messages.passes(kind, &text) => {
                // PAM goes on only after the answer, and may then wait for a touch.
                self.send(auth::Request::Answer(None));
                self.failed = kind == Prompt::Error;
                self.note = text;
            }
            auth::Outcome::Prompt(kind, text) => {
                self.stage = Stage::Prompt(kind);
                self.focus = match kind {
                    Prompt::Secret | Prompt::Visible => Control::Answer,
                    Prompt::Info | Prompt::Error => Control::Submit,
                };
                self.failed = kind == Prompt::Error || self.messages.failed();
                self.note = self.messages.note(kind, text);
            }
            auth::Outcome::Failed(error) => self.failure(error),
            auth::Outcome::Cancelled => self.choose(),
            auth::Outcome::Started => self.leave(),
        }

        self.screens.invalidate();
    }
}
