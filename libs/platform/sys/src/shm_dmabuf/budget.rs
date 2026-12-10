//! What clients may make the compositor pin, and how fast.
//!
//! Pinned pages are unswappable and each import costs device objects, so both are
//! capped per client and overall. Clients are connections: one program can open
//! many, so the overall caps are the bound that holds, and a reserved share keeps
//! many connections from starving the rest of them (`Budget::crowding`).
use std::collections::HashMap;
use std::hash::Hash;

/// Caps of a [`Budget`].
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub client_bytes: u64,
    pub total_bytes: u64,
    pub client_imports: usize,
    pub total_imports: usize,
    /// Bytes and imports every client gets even when the totals are spent: the
    /// heaviest client above this share gives way.
    pub reserved_bytes: u64,
    pub reserved_imports: usize,
    /// Imports one client may start per `rate_window_ns`.
    pub rate: u32,
    pub rate_window_ns: u64,
}

#[derive(Default)]
struct Usage {
    bytes: u64,
    imports: usize,
    window_start_ns: u64,
    started: u32,
}

/// Pinned bytes and imports per client and overall.
pub struct Budget<K> {
    limits: Limits,
    clients: HashMap<K, Usage>,
    bytes: u64,
    imports: usize,
}

impl<K: Hash + Eq + Clone> Budget<K> {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            clients: HashMap::new(),
            bytes: 0,
            imports: 0,
        }
    }

    fn usage(&self, client: &K) -> (u64, usize) {
        self.clients
            .get(client)
            .map_or((0, 0), |usage| (usage.bytes, usage.imports))
    }

    fn within_client(&self, client: &K, len: u64) -> bool {
        let (bytes, imports) = self.usage(client);

        bytes
            .checked_add(len)
            .is_some_and(|sum| sum <= self.limits.client_bytes)
            && imports < self.limits.client_imports
    }

    fn within_total(&self, len: u64) -> bool {
        self.bytes
            .checked_add(len)
            .is_some_and(|sum| sum <= self.limits.total_bytes)
            && self.imports < self.limits.total_imports
    }

    /// Whether `client` may pin one more import of `len` bytes.
    pub fn allows(&self, client: &K, len: u64) -> bool {
        self.within_client(client, len) && self.within_total(len)
    }

    /// The client that must give up an import so that `client` can pin `len` bytes:
    /// only the totals stand in the way, `client` stays within its reserved share,
    /// and the heaviest other client is above its own.
    pub fn crowding(&self, client: &K, len: u64) -> Option<K> {
        let (bytes, imports) = self.usage(client);
        let reserved = bytes
            .checked_add(len)
            .is_some_and(|sum| sum <= self.limits.reserved_bytes)
            && imports < self.limits.reserved_imports;

        if !reserved || !self.within_client(client, len) || self.within_total(len) {
            return None;
        }

        // Whichever total is spent decides who is heaviest.
        let by_imports = self.imports >= self.limits.total_imports;

        self.clients
            .iter()
            .filter(|(other, usage)| {
                *other != client
                    && (usage.bytes > self.limits.reserved_bytes
                        || usage.imports > self.limits.reserved_imports)
            })
            .max_by_key(|(_, usage)| {
                if by_imports {
                    (usage.imports as u64, usage.bytes)
                } else {
                    (usage.bytes, usage.imports as u64)
                }
            })
            .map(|(other, _)| other.clone())
    }

    /// Counts one import started by `client` at `now_ns`; false past its rate.
    pub fn start(&mut self, client: &K, now_ns: u64) -> bool {
        let window = self.limits.rate_window_ns;

        // Clients that only ever started imports leave no usage to release.
        if self.clients.len() > 4 * self.limits.total_imports.max(64) {
            self.clients.retain(|_, usage| {
                usage.imports > 0 || now_ns.saturating_sub(usage.window_start_ns) < window
            });
        }

        let usage = self.clients.entry(client.clone()).or_default();

        if now_ns.saturating_sub(usage.window_start_ns) >= window {
            usage.window_start_ns = now_ns;
            usage.started = 0;
        }

        if usage.started >= self.limits.rate {
            return false;
        }

        usage.started += 1;

        true
    }

    /// Charges one import of `len` bytes to `client`; false, charging nothing, past
    /// a cap.
    pub fn charge(&mut self, client: &K, len: u64) -> bool {
        if !self.allows(client, len) {
            return false;
        }

        let usage = self.clients.entry(client.clone()).or_default();
        usage.bytes += len;
        usage.imports += 1;
        self.bytes += len;
        self.imports += 1;

        true
    }

    /// Returns one import of `len` bytes charged to `client`.
    pub fn release(&mut self, client: &K, len: u64) {
        let Some(usage) = self.clients.get_mut(client) else {
            return;
        };

        if usage.imports == 0 {
            return;
        }

        let len = len.min(usage.bytes);
        usage.bytes -= len;
        usage.imports -= 1;
        self.bytes = self.bytes.saturating_sub(len);
        self.imports = self.imports.saturating_sub(1);
    }

    pub fn used(&self, client: &K) -> u64 {
        self.usage(client).0
    }

    pub fn total(&self) -> (u64, usize) {
        (self.bytes, self.imports)
    }
}

#[cfg(test)]
mod tests {
    use super::{Budget, Limits};

    const MIB: u64 = 1 << 20;

    fn limits() -> Limits {
        Limits {
            client_bytes: 256 * MIB,
            total_bytes: 512 * MIB,
            client_imports: 64,
            total_imports: 512,
            reserved_bytes: 64 * MIB,
            reserved_imports: 4,
            rate: 3,
            rate_window_ns: 1_000,
        }
    }

    #[test]
    fn a_client_pins_at_most_its_limit() {
        let mut budget = Budget::new(limits());
        let window = 43_687_936;

        // Six scale-2 Firefox buffers fit 256 MiB; the seventh copies.
        for _ in 0..6 {
            assert!(budget.charge(&"firefox", window));
        }

        assert!(!budget.charge(&"firefox", window));
        assert_eq!(budget.used(&"firefox"), 6 * window);

        // Other clients have their own budget; destroying a buffer returns its bytes.
        assert!(budget.charge(&"thunderbird", window));
        budget.release(&"firefox", window);
        assert!(budget.charge(&"firefox", window));

        for _ in 0..6 {
            budget.release(&"firefox", window);
        }

        assert_eq!(budget.used(&"firefox"), 0);
        budget.release(&"firefox", window);
        assert_eq!(
            budget.total(),
            (window, 1),
            "an extra release returns nothing"
        );
        assert!(!budget.charge(&"huge", u64::MAX));
    }

    #[test]
    fn many_connections_pin_no_more_than_the_total() {
        let mut budget = Budget::new(limits());

        // Each connection stays under its own 256 MiB; together they stop at 512.
        for client in 0..100 {
            for _ in 0..4 {
                budget.charge(&client, 60 * MIB);
            }
        }

        assert_eq!(budget.total(), (480 * MIB, 8));
        assert!(!budget.allows(&200, 60 * MIB));
        assert!(budget.allows(&200, 32 * MIB));
    }

    #[test]
    fn imports_are_capped_per_client_and_overall() {
        let mut budget = Budget::new(limits());

        for _ in 0..64 {
            assert!(budget.charge(&0, 4096));
        }

        assert!(!budget.charge(&0, 4096), "65th import of one client");

        for client in 1..8 {
            for _ in 0..64 {
                assert!(budget.charge(&client, 4096));
            }
        }

        assert_eq!(budget.total().1, 512);
        assert!(!budget.charge(&9, 4096), "513th import overall");
    }

    #[test]
    fn a_new_client_gets_its_share_of_import_slots() {
        let mut budget = Budget::new(limits());

        // Eight connections of one program take every slot.
        for client in 0..8 {
            for _ in 0..64 {
                budget.charge(&client, 4096);
            }
        }

        // The newcomer is owed four slots, each from a client above its share.
        for _ in 0..4 {
            assert!(!budget.allows(&9, 4096));

            let from = budget.crowding(&9, 4096).unwrap();
            assert!(from < 8);
            budget.release(&from, 4096);
            assert!(budget.charge(&9, 4096));
        }

        assert_eq!(budget.crowding(&9, 4096), None, "past its share it waits");
        assert_eq!(budget.total().1, 512);
    }

    #[test]
    fn a_new_client_gets_its_share_of_bytes() {
        let mut budget = Budget::new(limits());

        for client in ["a", "b"] {
            for _ in 0..4 {
                assert!(budget.charge(&client, 60 * MIB));
            }
        }

        assert_eq!(
            budget.crowding(&"a", 60 * MIB),
            None,
            "a is past its own share"
        );
        assert_eq!(
            budget.crowding(&"c", 16 * MIB),
            None,
            "fits: nobody gives way"
        );

        let from = budget.crowding(&"c", 60 * MIB).unwrap();
        budget.release(&from, 60 * MIB);
        assert!(budget.charge(&"c", 60 * MIB));
        assert_eq!(
            budget.crowding(&"c", 60 * MIB),
            None,
            "past its share it waits"
        );
        assert!(budget.total().0 <= 512 * MIB);
    }

    #[test]
    fn clients_within_their_share_never_give_way() {
        let mut budget = Budget::new(limits());

        for client in 0..8 {
            assert!(budget.charge(&client, 64 * MIB));
        }

        assert!(!budget.allows(&8, 64 * MIB));
        assert_eq!(budget.crowding(&8, 64 * MIB), None);
    }

    #[test]
    fn imports_start_at_a_bounded_rate() {
        let mut budget = Budget::new(limits());

        for now in [0, 10, 999] {
            assert!(budget.start(&"a", now));
        }

        assert!(!budget.start(&"a", 999));
        assert!(budget.start(&"b", 999), "another client has its own rate");
        assert!(budget.start(&"a", 1_000), "a new window");
        // A clock that steps back opens no window early.
        assert!(budget.start(&"a", 500));
        assert!(budget.start(&"a", 500));
        assert!(!budget.start(&"a", 500));
    }

    #[test]
    fn clients_that_only_started_imports_are_forgotten() {
        let mut budget = Budget::new(limits());

        for client in 0..10_000_u32 {
            budget.start(&client, u64::from(client) * 1_000);
        }

        assert!(budget.clients.len() <= 4 * 512 + 1);
    }
}
