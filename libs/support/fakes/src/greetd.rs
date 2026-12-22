//! A private greetd on a Unix socket (Python `greeter_cases.py`): the test plays greetd's side
//! of one conversation, request by request.

use std::io::{Read, Result, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;
use stilra_json::{Value, parse, quote};

/// One decoded greetd request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub kind: String,
    pub username: Option<String>,
    /// `Some(None)` is an explicit `null` answer.
    pub response: Option<Option<String>>,
    pub cmd: Vec<String>,
    pub env: Vec<String>,
}

/// What greetd answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Success,
    /// `auth_message_type` (`secret`, `visible`, `info`, `error`) and the text.
    AuthMessage(&'static str, String),
    /// `error_type` (`auth_error`, `error`) and the description.
    Error(&'static str, String),
}

impl Reply {
    /// The `Password:` prompt greetd sends first.
    pub fn password_prompt() -> Self {
        Self::AuthMessage("secret", "Password:".into())
    }

    /// The rejected-password error.
    pub fn wrong_password() -> Self {
        Self::Error("auth_error", "Wrong password".into())
    }

    fn json(&self) -> String {
        match self {
            Self::Success => r#"{"type":"success"}"#.into(),
            Self::AuthMessage(kind, text) => format!(
                r#"{{"type":"auth_message","auth_message_type":"{kind}","auth_message":{}}}"#,
                quote(text)
            ),
            Self::Error(kind, text) => format!(
                r#"{{"type":"error","error_type":"{kind}","description":{}}}"#,
                quote(text)
            ),
        }
    }
}

pub struct Greetd {
    listener: UnixListener,
}

/// One greeter connection.
pub struct Conversation(UnixStream);

impl Greetd {
    /// Listen on `path` (the greeter's `GREETD_SOCK`).
    pub fn bind(path: &Path) -> Result<Self> {
        Ok(Self {
            listener: UnixListener::bind(path)?,
        })
    }

    /// Wait for the greeter to connect.
    pub fn accept(&self) -> Result<Conversation> {
        let stream = self.listener.accept()?.0;
        stream.set_read_timeout(Some(crate::bus::TIMEOUT))?;

        Ok(Conversation(stream))
    }
}

fn decode(text: &str) -> Option<Request> {
    let root = parse(text.as_bytes()).ok()?;
    let text_of = |key: &str| root.get(key).as_str().map(str::to_string);
    let list_of = |key: &str| {
        root.get(key)
            .items()
            .iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect()
    };

    Some(Request {
        kind: text_of("type")?,
        username: text_of("username"),
        response: match root.get("response") {
            Value::Str(text) => Some(Some(text.clone())),
            Value::Null if root.has("response") => Some(None),
            _ => None,
        },
        cmd: list_of("cmd"),
        env: list_of("env"),
    })
}

impl Conversation {
    /// A second handle on the same connection, to answer from another thread than the one
    /// that reads.
    pub fn try_clone(&self) -> Result<Self> {
        self.0.try_clone().map(Self)
    }

    /// Read the next request without answering it.
    pub fn read(&mut self) -> Result<Request> {
        let mut size = [0; 4];
        self.0.read_exact(&mut size)?;
        let mut body = vec![0; u32::from_ne_bytes(size) as usize];
        self.0.read_exact(&mut body)?;

        decode(&String::from_utf8_lossy(&body)).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "bad greetd request")
        })
    }

    pub fn send(&mut self, reply: &Reply) -> Result<()> {
        let json = reply.json();
        let size = u32::try_from(json.len()).expect("small reply");

        self.0.write_all(&size.to_ne_bytes())?;

        self.0.write_all(json.as_bytes())
    }

    /// Read a request, assert its type is `kind`, answer it, return it.
    pub fn exchange(&mut self, kind: &str, reply: &Reply) -> Result<Request> {
        let request = self.read()?;
        assert_eq!(request.kind, kind, "greetd request {request:?}");
        self.send(reply)?;

        Ok(request)
    }

    /// One whole login: create session for `user`, prompt for a password, check it equals
    /// `password`, answer with `outcome`, then expect `start_session` after a success or
    /// `cancel_session` otherwise. Returns that last request.
    pub fn login_attempt(
        &mut self,
        user: &str,
        password: &str,
        outcome: &Reply,
    ) -> Result<Request> {
        let create = self.exchange("create_session", &Reply::password_prompt())?;
        assert_eq!(create.username.as_deref(), Some(user));
        let answer = self.exchange("post_auth_message_response", outcome)?;
        assert_eq!(answer.response, Some(Some(password.into())));

        let kind = if *outcome == Reply::Success {
            "start_session"
        } else {
            "cancel_session"
        };

        self.exchange(kind, &Reply::Success)
    }

    /// Bound a wait for the next request (default is [`crate::bus::TIMEOUT`]).
    pub fn set_timeout(&self, timeout: Duration) -> Result<()> {
        self.0.set_read_timeout(Some(timeout))
    }
}
