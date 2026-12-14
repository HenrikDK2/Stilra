//! Sign-in conversation and handoff to greetd.

use std::io;
use stilra_app::text_field::Credential;
use stilra_greetd::{Client, Prompt, Reply};
use stilra_ui::TextEdit;

pub enum Request {
    Create {
        user: String,
        password: TextEdit<Credential>,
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
}

impl Request {
    pub fn run(self, client: Option<Client>) -> Result {
        stilra_app::profiling::stage("service:greeter-auth", [0; 3], || self.exchange(client))
    }

    fn exchange(self, client: Option<Client>) -> Result {
        let result = client
            .map_or_else(Client::connect, Ok)
            .and_then(|mut client| {
                let state = match self {
                    Self::Create { .. } => "create",
                    Self::Answer(_) => "answer",
                    Self::Start { .. } => "start",
                    Self::Cancel => "cancel",
                };

                stilra_log::info!("auth", state = state, "greetd request");

                let response = match &self {
                    Self::Create { user, password } => {
                        let reply = client.create(user)?;

                        let asks_for_password = matches!(
                            &reply,
                            Reply::Message { kind: Prompt::Secret, text } if standard_password(text)
                        );

                        if !password.is_empty() && asks_for_password {
                            log_reply(&reply);
                            respond(&mut client, Some(password))
                        } else {
                            Ok(reply)
                        }
                    }
                    Self::Answer(answer) => respond(&mut client, answer.as_ref()),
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
                }?;
                log_reply(&response);

                let mut reusable = true;
                let outcome = match response {
                    Reply::Success => match self {
                        Self::Start { .. } => {
                            stilra_log::info!("session", "greetd accepted session start");
                            Outcome::Started
                        }
                        Self::Cancel => Outcome::Cancelled,
                        _ => Outcome::Ready,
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
                })
            });

        result.unwrap_or_else(|error: io::Error| {
            stilra_log::warn!("auth", "cannot reach greetd: {error}");
            Result {
                client: None,
                outcome: Outcome::Failed(format!("Cannot reach greetd: {error}")),
            }
        })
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

fn respond(client: &mut Client, answer: Option<&TextEdit<Credential>>) -> io::Result<Reply> {
    client.answer(answer.map(TextEdit::value))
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
            password,
        };
        assert!(matches!(request.run(None).outcome, Outcome::Failed(_)));
        assert!(dumps_disabled().unwrap());
    })
    .join()
    .unwrap();
}
