use files_ops::compress::PASSWORD_BYTES;
use stilra_app::{text_field::Credential, ui::TextEdit};
use stilra_sys::secret::SecretInput;

pub struct Passwords {
    pub password: TextEdit<Credential>,
    pub confirm: TextEdit<Credential>,
}

impl Passwords {
    pub fn new() -> Self {
        // Room for an entire extra UTF-8 character so overlong input becomes
        // visibly invalid instead of silently accepting a truncated password.
        let field = || Credential::field(PASSWORD_BYTES + 4);
        Self {
            password: field(),
            confirm: field(),
        }
    }

    pub fn error(&self) -> Option<&'static str> {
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

    pub fn take(mut self) -> SecretInput {
        self.password
            .consume(|field| std::mem::replace(field.input(), SecretInput::new(0)))
    }
}

impl Default for Passwords {
    fn default() -> Self {
        Self::new()
    }
}
