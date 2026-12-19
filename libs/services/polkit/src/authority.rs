//! Registration messages are addressed to the pinned unique authority owner.
use super::PATH;
use stilra_dbus::{Message, Value};

pub fn registration(owner: &str, session: &str, locale: Option<&str>) -> Message {
    let subject = Value::Struct(vec![
        Value::String("unix-session".into()),
        Value::dict_sv([("session-id".into(), Value::String(session.into()))]),
    ]);
    let mut body = vec![subject];

    let method = match locale {
        Some(locale) => {
            body.push(Value::String(locale.into()));
            "RegisterAuthenticationAgent"
        }
        None => "UnregisterAuthenticationAgent",
    };

    body.push(Value::String(PATH.into()));

    stilra_dbus::Proxy::new(
        "/org/freedesktop/PolicyKit1/Authority",
        "org.freedesktop.PolicyKit1.Authority",
    )
    .call(owner, method, body)
}

/// A validated challenge. Never derive Debug because the cookie is confidential.
pub struct Challenge {
    pub message: String,
    pub action: String,
    pub details: Vec<String>,
    pub cookie: String,
    pub users: Vec<super::identity::Account>,
}

impl Challenge {
    pub fn parse(body: &[Value]) -> Option<Self> {
        let [
            Value::String(action),
            Value::String(message),
            Value::String(_),
            Value::Array(detail_type, entries),
            Value::String(cookie),
            Value::Array(identity_type, identities),
        ] = body
        else {
            return None;
        };

        if cookie.is_empty()
            || cookie.len() > 2048
            || cookie.contains(['\n', '\r', '\0'])
            || detail_type.signature() != "{ss}"
            || identity_type.signature() != "(sa{sv})"
        {
            return None;
        }

        let mut details: Vec<_> = entries
            .iter()
            .map(|entry| {
                let Value::Entry(key, value) = entry else {
                    return None;
                };

                let (Value::String(key), Value::String(value)) = (&**key, &**value) else {
                    return None;
                };

                Some((key, value))
            })
            .collect::<Option<_>>()?;
        details.sort_by_key(|(key, _)| !matches!(key.as_str(), "command" | "command_line"));
        let details = details
            .into_iter()
            .map(|(key, value)| format!("{key}: {value}"))
            .collect();
        let users = super::identity::resolve(identities)?;

        Some(Self {
            action: action.clone(),
            message: message.clone(),
            details,
            cookie: cookie.clone(),
            users,
        })
    }
}

impl Challenge {
    fn erase_cookie(&mut self) {
        // SAFETY: Exclusive owner of `cookie`; overwriting bytes with 0x00 preserves UTF-8.
        stilra_sys::secret::erase(unsafe { self.cookie.as_bytes_mut() });
        self.cookie.clear();
    }
}

impl Drop for Challenge {
    fn drop(&mut self) {
        self.erase_cookie();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erase_cookie_zeroizes_and_clears_challenge_cookie() {
        let mut challenge = Challenge {
            message: String::new(),
            action: String::new(),
            details: Vec::new(),
            cookie: String::from("secret-polkit-cookie-token"),
            users: Vec::new(),
        };
        challenge.erase_cookie();
        assert!(challenge.cookie.is_empty());

        let mut cookie = String::from("secret-polkit-cookie-token");
        // SAFETY: Exclusive owner of `cookie`; overwriting bytes with 0x00 preserves UTF-8.
        stilra_sys::secret::erase(unsafe { cookie.as_bytes_mut() });
        assert!(cookie.as_bytes().iter().all(|&b| b == 0));
    }
}
