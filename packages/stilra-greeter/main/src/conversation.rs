//! The replies of a sign-in conversation: what they show and what follows them.

use super::{App, Stage, auth};
use stilra_greetd::Prompt;
use stilra_lock_screen::sign_in::Control;

impl App {
    pub(super) fn received(&mut self, result: auth::Result) {
        self.client = result.client;

        match result.outcome {
            auth::Outcome::Ready => match self.messages.read_at(stilra_wlclient::monotonic_ns()) {
                Some(read_ns) => self.stage = Stage::Reading(read_ns),
                None => self.start_session(),
            },
            auth::Outcome::Prompt(kind, text) if self.passes(kind, &text) => {
                // PAM goes on only after the answer, and may then wait for a touch.
                self.send(auth::Request::Continue {
                    password: result.password,
                });
                self.failed = self.messages.failed();
                self.messages.shown().clone_into(&mut self.note);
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

        self.screens.invalidate_content();
    }

    fn passes(&mut self, kind: Prompt, text: &str) -> bool {
        self.messages
            .passes(kind, text, stilra_wlclient::monotonic_ns())
    }

    /// Starts the session once the last message has been up long enough; until then, when
    /// to look again.
    pub(super) fn finish_reading(&mut self, now_ns: u64) -> u64 {
        match self.stage {
            Stage::Reading(read_ns) if now_ns < read_ns => read_ns,
            Stage::Reading(_) => {
                self.start_session();
                u64::MAX
            }
            _ => u64::MAX,
        }
    }

    pub(super) fn start_session(&mut self) {
        self.sessions.starting = Some(self.sessions.selected);
        let session = self.sessions.current();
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
}
