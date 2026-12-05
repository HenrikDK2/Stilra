//! Sign-in conversation and handoff to greetd.

use std::io;
use stilra_greetd::{Client, Prompt, Reply};

pub enum Request {
    Create(String),
    Answer(Option<String>),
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
    pub fn run(mut self, client: Option<Client>) -> Result {
        let result = client
            .map_or_else(Client::connect, Ok)
            .and_then(|mut client| {
                let response = match &mut self {
                    Self::Create(user) => client.create(user),
                    Self::Answer(answer) => {
                        let result = client.answer(answer.as_deref());

                        if let Some(text) = answer {
                            let mut bytes = std::mem::take(text).into_bytes();
                            bytes.fill(0);
                        }

                        result
                    }
                    Self::Start { command, desktop } => client.start(command, desktop),
                    Self::Cancel => client.cancel(),
                }?;

                let outcome = match response {
                    Reply::Success => match self {
                        Self::Start { .. } => Outcome::Started,
                        Self::Cancel => Outcome::Cancelled,
                        _ => Outcome::Ready,
                    },
                    Reply::Message { kind, text } => Outcome::Prompt(kind, text),
                    Reply::Error { denied, text } => {
                        if !matches!(self, Self::Cancel) {
                            let _ = client.cancel();
                        }

                        Outcome::Failed(if denied {
                            format!("Sign-in failed: {text}")
                        } else {
                            text
                        })
                    }
                };

                Ok(Result {
                    client: Some(client),
                    outcome,
                })
            });

        result.unwrap_or_else(|error: io::Error| Result {
            client: None,
            outcome: Outcome::Failed(format!("Cannot reach greetd: {error}")),
        })
    }
}
