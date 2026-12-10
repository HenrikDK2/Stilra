//! Popup expiry policy: urgency defaults, client timeout limits, sticky rules.

use crate::Policy;

/// Timeout value that asks the server to choose.
pub(crate) const SERVER_DEFAULT: i32 = -1;
const URGENCY_LOW: u8 = 0;
const URGENCY_CRITICAL: u8 = 2;
const CLIENT_MIN_MS: i32 = 1500;
const CLIENT_MAX_MS: i32 = 60_000;

/// Which client requests for "never expire" (timeout 0) are honored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sticky {
    /// Critical, resident and progress notifications only.
    Critical,
    Always,
    Never,
}

/// How long a popup with `deadline` was set to live, measured from now.
pub(crate) fn lifetime(deadline: Option<std::time::Instant>) -> std::time::Duration {
    deadline.map_or(std::time::Duration::ZERO, |at| {
        at.saturating_duration_since(stilra_sys::time::instant())
    })
}

impl Policy {
    /// Popup lifetime in milliseconds for a `Notify` timeout; 0 stays until dismissed.
    pub(crate) fn delay_ms(&self, timeout: i32, urgency: u8, keeps: bool) -> i32 {
        let by_urgency = match urgency {
            URGENCY_LOW => self.timeout_low,
            URGENCY_CRITICAL => self.timeout_critical,
            _ => self.timeout_ms,
        };

        match timeout {
            SERVER_DEFAULT => by_urgency,
            0 => {
                let sticky = match self.sticky {
                    Sticky::Always => true,
                    Sticky::Critical => urgency == URGENCY_CRITICAL || keeps,
                    Sticky::Never => false,
                };

                if sticky { 0 } else { by_urgency }
            }
            explicit if self.honor_exact => explicit,
            explicit => explicit.clamp(CLIENT_MIN_MS, CLIENT_MAX_MS),
        }
    }
}
