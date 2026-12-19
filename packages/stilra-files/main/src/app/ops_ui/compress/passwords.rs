use files_ops::compress::PASSWORD_BYTES;
use stilra_app::{text_field::Credential, ui::TextEdit};
use stilra_sys::secret::SecretInput;

pub(super) struct Passwords {
    pub(super) password: TextEdit<Credential>,
    pub(super) confirm: TextEdit<Credential>,
}

impl Passwords {
    pub(super) fn new() -> Self {
        // Room for an entire extra UTF-8 character so overlong input becomes
        // visibly invalid instead of silently accepting a truncated password.
        let field = || Credential::field(PASSWORD_BYTES + 4);
        Self {
            password: field(),
            confirm: field(),
        }
    }

    pub(super) fn error(&self) -> Option<&'static str> {
        if self.password.value().len() > PASSWORD_BYTES
            || self.confirm.value().len() > PASSWORD_BYTES
        {
            Some("Password exceeds 255 bytes")
        } else if !self.confirm.is_empty() && self.password.value() != self.confirm.value() {
            Some("Passwords do not match")
        } else {
            None
        }
    }

    pub(super) fn take(mut self) -> SecretInput {
        self.password
            .consume(|field| std::mem::replace(field.input(), SecretInput::new(0)))
    }
}
