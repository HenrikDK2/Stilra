use std::ops::Deref;
use stilra_sys::secret::erase;

/// Immutable until handed to the credential-protected NetworkManager connection.
/// Independent copies held for retries, updates and saves erase on drop.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::secret_agent) struct Secret(String);

impl Secret {
    pub(super) fn into_wire(mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl From<&str> for Secret {
    fn from(value: &str) -> Self {
        Self(value.into())
    }
}

impl From<String> for Secret {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl Deref for Secret {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        erase(&mut std::mem::take(&mut self.0).into_bytes());
    }
}
