//! Activation tokens and the windows waiting for attention.

use std::hash::{BuildHasher, RandomState};
use wayland_server::{backend::ClientId, protocol::wl_surface};

/// How long a token stays fresh, before `WM_TEST_TIME_SCALE`.
const LIFETIME_NS: u64 = 10_000_000_000;

/// Tokens the compositor issued for processes it starts; older ones are forgotten.
const KEPT_TOKENS: usize = 32;

/// Live tokens one client may hold; its older ones are forgotten.
const CLIENT_TOKENS: usize = 8;

/// What a client set on a token before `commit`.
#[derive(Default)]
pub struct TokenRequest {
    pub app_id: Option<String>,
    pub app_image: Option<Vec<u8>>,
    pub serial: Option<u32>,
    pub surface: Option<wl_surface::WlSurface>,
    pub committed: bool,
}

struct Issued {
    name: String,
    valid: bool,
    issued_ns: u64,
    /// The client that asked for it; `None` for tokens the compositor issued itself, which
    /// clients' tokens never push out.
    owner: Option<u64>,
}

/// Issued tokens and windows waiting for attention.
pub struct Activation {
    issued: Vec<Issued>,
    keys: RandomState,
    count: u64,
    lifetime_ns: u64,
    /// Toplevel surface ids marked urgent; cleared when focused or gone.
    pub urgent: Vec<u32>,
}

impl Default for Activation {
    fn default() -> Self {
        Self {
            issued: Vec::new(),
            keys: RandomState::new(),
            count: 0,
            lifetime_ns: LIFETIME_NS,
            urgent: Vec::new(),
        }
    }
}

impl Activation {
    /// Shorten the token lifetime for tests (`WM_TEST_TIME_SCALE`).
    pub fn set_time_scale(&mut self, scale: u32) {
        self.lifetime_ns = LIFETIME_NS / u64::from(scale.max(1));
    }

    /// Whether toplevel surface `id` waits for attention.
    pub fn is_urgent(&self, id: u32) -> bool {
        self.urgent.contains(&id)
    }

    /// Marks or unmarks toplevel surface `id`; true when that changed anything.
    pub fn set_urgent(&mut self, id: u32, urgent: bool) -> bool {
        let known = self.urgent.contains(&id);

        match (urgent, known) {
            (true, false) => self.urgent.push(id),
            (false, true) => self.urgent.retain(|marked| *marked != id),
            _ => return false,
        }

        true
    }

    /// A new unguessable token name for a process the compositor starts.
    pub fn issue(&mut self, valid: bool) -> String {
        self.issue_for(valid, None)
    }

    /// A token for `client`'s request, or the compositor's own when it is `None`.
    pub fn issue_for(&mut self, valid: bool, client: Option<&ClientId>) -> String {
        let owner = client.map(|client| self.keys.hash_one(client));
        self.issue_owned(valid, owner)
    }

    fn issue_owned(&mut self, valid: bool, owner: Option<u64>) -> String {
        self.count += 1;

        let now = stilra_sys::time::monotonic_ns();
        let secret = self.keys.hash_one((self.count, now));
        let name = format!("wm-{secret:016x}-{}", self.count);
        let lifetime = self.lifetime_ns;
        self.issued
            .retain(|issued| now.saturating_sub(issued.issued_ns) <= lifetime);

        let kept = if owner.is_some() {
            CLIENT_TOKENS
        } else {
            KEPT_TOKENS
        };
        let same = |issued: &Issued| issued.owner == owner;

        let held = self.issued.iter().filter(|i| same(i)).count();

        if held >= kept
            && let Some(oldest) = self.issued.iter().position(same)
        {
            self.issued.remove(oldest);
        }

        self.issued.push(Issued {
            name: name.clone(),
            valid,
            issued_ns: now,
            owner,
        });

        name
    }

    /// Use up token `name`; true when it was valid and is still fresh.
    pub fn redeem(&mut self, name: &str) -> bool {
        let Some(index) = self.issued.iter().position(|issued| issued.name == name) else {
            return false;
        };

        let issued = self.issued.remove(index);
        let age = stilra_sys::time::monotonic_ns().saturating_sub(issued.issued_ns);

        issued.valid && age <= self.lifetime_ns
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(n: u64) -> Option<u64> {
        Some(n)
    }

    #[test]
    fn client_tokens_never_evict_compositor_tokens() {
        let mut activation = Activation::default();
        let launch = activation.issue(true);

        for _ in 0..1000 {
            activation.issue_owned(true, client(1));
        }

        assert!(activation.redeem(&launch), "the launch token survived");
    }

    #[test]
    fn one_client_holds_a_bounded_number_of_tokens() {
        let mut activation = Activation::default();
        let first = activation.issue_owned(true, client(1));

        for _ in 0..CLIENT_TOKENS * 4 {
            activation.issue_owned(true, client(1));
        }

        let held = activation
            .issued
            .iter()
            .filter(|issued| issued.owner == client(1))
            .count();
        assert!(held <= CLIENT_TOKENS + 1, "{held} tokens held");
        assert!(!activation.redeem(&first), "its oldest token was forgotten");
    }
}
