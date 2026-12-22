//! PAM messages that ask nothing.
//!
//! PAM waits for an answer to them too. "Touch your security key" is one: the module looks at
//! the key only after the answer, so waiting for the user would look frozen.

use crate::auth::standard_password;
use stilra_greetd::Prompt;

/// Messages answered in a row before the user has to confirm one, so that a module that never
/// stops cannot keep the greeter busy.
const LIMIT: usize = 16;

/// What PAM said since the last step of the user.
#[derive(Default)]
pub struct Messages {
    count: usize,
    error: String,
}

impl Messages {
    /// Whether the greeter answers this message itself. It keeps an error for the next prompt.
    pub fn passes(&mut self, kind: Prompt, text: &str) -> bool {
        if matches!(kind, Prompt::Secret | Prompt::Visible) || self.count == LIMIT {
            return false;
        }

        self.count += 1;

        if kind == Prompt::Error {
            text.clone_into(&mut self.error);
        }

        true
    }

    pub fn failed(&self) -> bool {
        !self.error.is_empty()
    }

    /// The line under the field for a message the user answers.
    pub fn note(&mut self, kind: Prompt, text: String) -> String {
        let error = std::mem::take(&mut self.error);

        if kind == Prompt::Secret && standard_password(&text) {
            error
        } else if error.is_empty() || matches!(kind, Prompt::Info | Prompt::Error) {
            text
        } else {
            format!("{error} · {text}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_pass_and_the_last_error_stays_with_the_next_prompt() {
        let mut messages = Messages::default();
        assert!(messages.passes(Prompt::Info, "Touch your security key"));
        assert!(!messages.failed());
        assert!(!messages.passes(Prompt::Secret, "Password:"));
        assert_eq!(messages.note(Prompt::Secret, "Password:".into()), "");

        assert!(messages.passes(Prompt::Error, "Your password has expired"));
        assert!(messages.passes(Prompt::Info, "Changing it"));
        assert!(messages.failed());
        assert_eq!(
            messages.note(Prompt::Secret, "New password:".into()),
            "Your password has expired · New password:"
        );
        assert!(messages.passes(Prompt::Error, "Try again"));
        assert_eq!(
            messages.note(Prompt::Secret, "Password: ".into()),
            "Try again"
        );
    }

    #[test]
    fn an_endless_stream_of_messages_waits_for_the_user() {
        let mut messages = Messages::default();
        let passed = (0..100)
            .take_while(|_| messages.passes(Prompt::Info, "again"))
            .count();
        assert_eq!(passed, LIMIT);
        assert!(!messages.passes(Prompt::Error, "again"));
    }
}
