//! Blocking greetd IPC, intended for a worker outside the UI loop.

mod json;

use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

const LIMIT: usize = 64 * 1024;

/// What PAM needs before it can continue.
///
/// ```
/// use stilra_greetd::Prompt;
/// assert_ne!(Prompt::Secret, Prompt::Visible);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Prompt {
    Secret,
    Visible,
    Info,
    Error,
}

/// Reply to a single greetd request.
///
/// ```
/// # use stilra_greetd::Reply;
/// assert!(matches!(Reply::Success, Reply::Success));
/// ```
pub enum Reply {
    Success,
    Message { kind: Prompt, text: String },
    Error { denied: bool, text: String },
}

/// One connection to the greeter socket.
///
/// ```no_run
/// # use stilra_greetd::Client;
/// let mut client = Client::connect()?;
/// let reply = client.create("alex")?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Client(UnixStream);

impl Client {
    pub fn connect() -> io::Result<Self> {
        let path = std::env::var_os("GREETD_SOCK")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "GREETD_SOCK is unset"))?;
        let socket = UnixStream::connect(path)?;
        socket.set_read_timeout(Some(Duration::from_secs(120)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;

        Ok(Self(socket))
    }

    pub fn create(&mut self, user: &str) -> io::Result<Reply> {
        self.exchange(format!(
            r#"{{"type":"create_session","username":{}}}"#,
            json::quote(user)
        ))
    }

    pub fn answer(&mut self, answer: Option<&str>) -> io::Result<Reply> {
        let value = answer.map_or_else(|| "null".into(), json::quote);
        let request = format!(r#"{{"type":"post_auth_message_response","response":{value}}}"#);
        value.into_bytes().fill(0);

        self.exchange(request)
    }

    pub fn cancel(&mut self) -> io::Result<Reply> {
        self.exchange(r#"{"type":"cancel_session"}"#.into())
    }

    pub fn start(&mut self, command: &[String], desktop: &str) -> io::Result<Reply> {
        // greetd joins cmd with spaces and runs it through the user's shell.
        let words = command
            .iter()
            .map(|word| json::quote(&format!("'{}'", word.replace('\'', "'\\''"))))
            .collect::<Vec<_>>()
            .join(",");
        let desktop = json::quote(&format!("XDG_CURRENT_DESKTOP={desktop}"));
        let session_type = r#""XDG_SESSION_TYPE=wayland""#;

        self.exchange(format!(
            r#"{{"type":"start_session","cmd":[{words}],"env":[{session_type},{desktop}]}}"#
        ))
    }

    fn exchange(&mut self, request: String) -> io::Result<Reply> {
        let mut bytes = request.into_bytes();

        let write = if bytes.len() <= LIMIT {
            self.0
                .write_all(&(bytes.len() as u32).to_ne_bytes())
                .and_then(|()| self.0.write_all(&bytes))
        } else {
            Err(invalid())
        };
        bytes.fill(0);
        write?;

        let mut header = [0; 4];
        self.0.read_exact(&mut header)?;
        let length = u32::from_ne_bytes(header) as usize;

        if length > LIMIT {
            return Err(invalid());
        }

        bytes.resize(length, 0);
        self.0.read_exact(&mut bytes)?;
        let response = std::str::from_utf8(&bytes).map_err(|_| invalid())?;

        reply(response)
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid greetd message")
}

fn reply(response: &str) -> io::Result<Reply> {
    let mut fields = json::object(response).ok_or_else(invalid)?;

    match fields.remove("type").as_deref() {
        Some("success") => Ok(Reply::Success),
        Some("error") => Ok(Reply::Error {
            denied: fields.remove("error_type").ok_or_else(invalid)? == "auth_error",
            text: fields.remove("description").ok_or_else(invalid)?,
        }),
        Some("auth_message") => {
            let kind = match fields.remove("auth_message_type").as_deref() {
                Some("secret") => Prompt::Secret,
                Some("visible") => Prompt::Visible,
                Some("info") => Prompt::Info,
                Some("error") => Prompt::Error,
                _ => return Err(invalid()),
            };

            Ok(Reply::Message {
                kind,
                text: fields.remove("auth_message").ok_or_else(invalid)?,
            })
        }
        _ => Err(invalid()),
    }
}
