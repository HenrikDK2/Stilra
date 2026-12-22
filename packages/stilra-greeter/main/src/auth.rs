//! Sign-in conversation and handoff to greetd.

use std::io;
use stilra_app::text_field::Credential;
use stilra_greetd::{Client, Prompt, Reply};
use stilra_ui::TextEdit;

pub enum Request {
    Create {
        user: String,
        password: Option<TextEdit<Credential>>,
    },
    /// Go on after a message that asks nothing, still holding the password for its prompt.
    Continue {
        password: Option<TextEdit<Credential>>,
    },
    Answer(Option<TextEdit<Credential>>),
    Start {
        command: Vec<String>,
        desktop: String,
    },
    Cancel,
}

pub enum Outcome {
    Ready,
    Prompt(Prompt, String),
    Failed(String),
    Started,
    Cancelled,
}

pub struct Result {
    pub client: Option<Client>,
    pub outcome: Outcome,
    /// The password typed in advance, if no prompt has asked for it yet.
    pub password: Option<TextEdit<Credential>>,
}

impl Request {
    pub fn run(self, client: Option<Client>) -> Result {
        stilra_app::profiling::stage("service:greeter-auth", [0; 3], || self.exchange(client))
    }

    fn exchange(self, client: Option<Client>) -> Result {
        client
            .map_or_else(Client::connect, Ok)
            .and_then(|client| self.converse(client))
            .unwrap_or_else(|error| {
                stilra_log::warn!("auth", "cannot reach greetd: {error}");
                Result {
                    client: None,
                    outcome: Outcome::Failed(format!("Cannot reach greetd: {error}")),
                    password: None,
                }
            })
    }

    fn converse(mut self, mut client: Client) -> io::Result<Result> {
        stilra_log::info!("auth", state = self.name(), "greetd request");
        let reply = self.send(&mut client)?;
        log_reply(&reply);

        let mut reusable = true;
        let outcome = match reply {
            Reply::Success => match self {
                Self::Start { .. } => {
                    stilra_log::info!("session", "greetd accepted session start");
                    Outcome::Started
                }
                Self::Cancel => Outcome::Cancelled,
                Self::Create { .. } | Self::Continue { .. } | Self::Answer(_) => Outcome::Ready,
            },
            Reply::Message { kind, text } => Outcome::Prompt(kind, text),
            Reply::Error { denied, text } => {
                if matches!(self, Self::Start { .. }) {
                    stilra_log::warn!("session", denied = denied, "start refused");
                }

                reusable = !matches!(self, Self::Cancel) && cancel_for_retry(&mut client);

                Outcome::Failed(if denied {
                    format!("Sign-in failed: {text}")
                } else {
                    text
                })
            }
        };

        Ok(Result {
            client: reusable.then_some(client),
            outcome,
            password: self.unspent_password(),
        })
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Create { .. } => "create",
            Self::Continue { .. } | Self::Answer(_) => "answer",
            Self::Start { .. } => "start",
            Self::Cancel => "cancel",
        }
    }

    fn unspent_password(self) -> Option<TextEdit<Credential>> {
        match self {
            Self::Create { password, .. } | Self::Continue { password } => password,
            Self::Answer(_) | Self::Start { .. } | Self::Cancel => None,
        }
    }

    fn send(&mut self, client: &mut Client) -> io::Result<Reply> {
        match self {
            Self::Create { user, password } => {
                let reply = client.create(user)?;
                answer_password_prompt(client, reply, password)
            }
            Self::Continue { password } => {
                let reply = client.answer(None)?;
                answer_password_prompt(client, reply, password)
            }
            Self::Answer(answer) => client.answer(answer.as_ref().map(TextEdit::value)),
            Self::Start { command, desktop } => {
                client.start(command, desktop).inspect_err(|error| {
                    stilra_log::warn!(
                        "session",
                        errno = error.raw_os_error(),
                        "greetd start failed: {error}"
                    );
                })
            }
            Self::Cancel => client.cancel(),
        }
    }
}

/// Answers a password prompt with the password typed in advance, which is good for one prompt.
fn answer_password_prompt(
    client: &mut Client,
    reply: Reply,
    password: &mut Option<TextEdit<Credential>>,
) -> io::Result<Reply> {
    let asks_for_password = matches!(
        &reply,
        Reply::Message { kind: Prompt::Secret, text } if standard_password(text)
    );

    if asks_for_password && let Some(password) = password.take() {
        log_reply(&reply);
        client.answer(Some(password.value()))
    } else {
        Ok(reply)
    }
}

fn cancel_for_retry(client: &mut Client) -> bool {
    match client.cancel() {
        Ok(reply) => {
            log_reply(&reply);
            // A rejected cancellation does not confirm that the conversation reset.
            matches!(reply, Reply::Success)
        }
        Err(error) => {
            stilra_log::warn!("auth", "greetd cleanup failed: {error}");
            false
        }
    }
}

fn log_reply(reply: &Reply) {
    match reply {
        Reply::Success => stilra_log::info!("auth", reply = "success", "greetd reply"),
        Reply::Message { kind, .. } => {
            stilra_log::info!("auth", reply = "prompt", kind = kind, "greetd reply")
        }
        Reply::Error { denied, .. } => {
            stilra_log::warn!("auth", reply = "error", denied = denied, "greetd reply")
        }
    }
}

// Only the conventional password prompt can consume a pre-entered password.
pub fn standard_password(text: &str) -> bool {
    text.trim()
        .trim_end_matches(':')
        .eq_ignore_ascii_case("password")
}

#[cfg(test)]
mod tests;

#[test]
fn dump_protection_precedes_input_and_covers_authentication() {
    use std::{env, process::Command};
    use stilra_sys::secret::dumps_disabled;

    // Dumpability applies to the whole process. Isolate this check from
    // other tests and make both display and authentication unavailable.
    if env::var("WAYLAND_DISPLAY").as_deref() != Ok("/dev/null") {
        let status = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("XDG_DATA_DIRS", "/dev/null")
            .env("WAYLAND_DISPLAY", "/dev/null")
            .arg("dump_protection_precedes_input_and_covers_authentication")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    assert!(crate::run().is_err());
    assert!(dumps_disabled().unwrap());
    std::thread::spawn(|| {
        let mut password = Credential::field(32);
        password.insert('x');
        assert!(dumps_disabled().unwrap());
        let request = Request::Create {
            user: "fixture".into(),
            password: Some(password),
        };
        assert!(matches!(request.run(None).outcome, Outcome::Failed(_)));
        assert!(dumps_disabled().unwrap());
    })
    .join()
    .unwrap();
}
