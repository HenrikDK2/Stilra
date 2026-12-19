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
/// ```text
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
/// ```text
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
        // Even a control byte expands to at most six JSON bytes. Never
        // relocate a partially serialized password into a new allocation.
        const PREFIX: &str = r#"{"type":"post_auth_message_response","response":"#;
        let length = answer.map_or(0, str::len);
        if length > LIMIT {
            return Err(invalid());
        }
        let mut request = String::with_capacity(PREFIX.len() + 5 + 6 * length);
        request.push_str(PREFIX);
        match answer {
            Some(text) => json::quote_into(&mut request, text),
            None => request.push_str("null"),
        }
        request.push('}');

        self.exchange(request)
    }

    pub fn cancel(&mut self) -> io::Result<Reply> {
        self.exchange(r#"{"type":"cancel_session"}"#.into())
    }

    pub fn start(&mut self, command: &[String], desktop: &str) -> io::Result<Reply> {
        // greetd joins cmd with spaces and runs it through the user's shell.
        // Leave safe bare words unquoted so non-POSIX shells such as Nushell
        // execute the command instead of evaluating a single-quoted string literal.
        let words = command
            .iter()
            .map(|word| json::quote(&shell_word(word)))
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
        stilra_sys::secret::erase(&mut bytes);
        write?;

        read_reply(&mut self.0, &mut bytes)
    }
}

fn read_reply(mut reader: impl Read, bytes: &mut Vec<u8>) -> io::Result<Reply> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let length = u32::from_ne_bytes(header) as usize;

    if length > LIMIT {
        return Err(invalid());
    }

    bytes.resize(length, 0);
    reader.read_exact(bytes)?;
    let response = std::str::from_utf8(bytes).map_err(|_| invalid())?;

    reply(response)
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

fn shell_word(word: &str) -> String {
    if !word.is_empty()
        && word.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'/' | b'.' | b'-' | b'_' | b'+' | b':' | b'@' | b'=')
        })
    {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(frame: &[u8]) -> Result<Reply, io::ErrorKind> {
        read_reply(frame, &mut Vec::new()).map_err(|error| error.kind())
    }

    #[test]
    fn shell_word_leaves_plain_commands_unquoted_for_nushell_and_quotes_specials() {
        assert_eq!(shell_word("/usr/bin/stilra-wm"), "/usr/bin/stilra-wm");
        assert_eq!(shell_word("--config=/etc/stilra"), "--config=/etc/stilra");
        assert_eq!(shell_word("arg with space"), "'arg with space'");
        assert_eq!(shell_word("it's"), "'it'\\''s'");
        assert_eq!(shell_word(""), "''");
    }

    #[test]
    fn frame_limit_and_truncation() {
        let body = br#"{"type":"success"}"#;
        let mut frame = (LIMIT as u32).to_ne_bytes().to_vec();
        frame.extend(body);
        frame.resize(4 + LIMIT, b' ');
        assert!(matches!(decode(&frame), Ok(Reply::Success)));

        for end in [0, 3, 4, frame.len() - 1] {
            assert!(matches!(
                decode(&frame[..end]),
                Err(io::ErrorKind::UnexpectedEof)
            ));
        }

        for length in [0, LIMIT as u32 + 1, u32::MAX] {
            assert!(matches!(
                decode(&length.to_ne_bytes()),
                Err(io::ErrorKind::InvalidData)
            ));
        }

        let invalid_utf8 = [1u32.to_ne_bytes().as_slice(), &[0xff]].concat();
        assert!(matches!(
            decode(&invalid_utf8),
            Err(io::ErrorKind::InvalidData)
        ));
    }

    #[test]
    fn reply_json_handles_surrogate_pairs_and_rejects_malformed_escapes() {
        let prompt =
            r#"{"type":"auth_message","auth_message_type":"info","auth_message":"\uD83D\uDD12"}"#;
        assert!(
            matches!(reply(prompt), Ok(Reply::Message { kind: Prompt::Info, text }) if text == "🔒")
        );
        let unusual = "\0\n\\\"é";
        assert_eq!(
            json::object(&format!(r#"{{"field":{}}}"#, json::quote(unusual))).unwrap()["field"],
            unusual
        );

        for message in [
            r#"{"type":"\uD83D"}"#,
            r#"{"type":"\uDD12"}"#,
            r#"{"type":"\u00XZ"}"#,
            r#"{"type":"success","type":"success"}"#,
            r#"{"type":"success"} trailing"#,
        ] {
            assert!(reply(message).is_err(), "{message}");
        }
    }

    #[test]
    fn escaped_answer_is_sent_once_and_writer_errors_propagate() {
        let (client, mut peer) = UnixStream::pair().unwrap();
        let mut client = Client(client);
        let response = br#"{"type":"success"}"#;
        peer.write_all(&(response.len() as u32).to_ne_bytes())
            .unwrap();
        peer.write_all(response).unwrap();
        let answer = "synthetic-erasure-canary\n\"\\";
        assert!(matches!(client.answer(Some(answer)), Ok(Reply::Success)));
        let mut length = [0; 4];
        peer.read_exact(&mut length).unwrap();
        let mut bytes = [0; 128];
        let body = &mut bytes[..u32::from_ne_bytes(length) as usize];
        peer.read_exact(body).unwrap();
        assert_eq!(
        body,
        br#"{"type":"post_auth_message_response","response":"synthetic-erasure-canary\u000a\"\\"}"#
    );
        drop(peer);
        assert!(client.answer(Some(answer)).is_err());
    }
}
