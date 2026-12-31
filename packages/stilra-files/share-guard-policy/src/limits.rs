//! Every threshold in one place for review. Samba enforces the account
//! lockout itself; the NixOS module applies the same values with pdbedit.

/// Bad passwords before Samba locks a share account.
pub const LOCKOUT_ATTEMPTS: u32 = 5;
/// How long Samba keeps the account locked, and resets its bad count.
pub const LOCKOUT_MINUTES: u64 = 30;
/// A second lockout within this window disables the account and bans
/// every source that contributed failures.
pub const STRIKE_WINDOW_SECS: u64 = 24 * 60 * 60;

/// Failed sign-ins from one source, for any user name, before a block.
pub const SOURCE_FAILURES: usize = 10;
pub const SOURCE_WINDOW_SECS: u64 = 60 * 60;
/// The kernel expires the temporary block; a second one within
/// [`STRIKE_WINDOW_SECS`] becomes permanent.
pub const SOURCE_BLOCK_SECS: u64 = 60 * 60;

/// A device waiting for Allow reaches its owner once per this long.
pub const NOTICE_SECS: u64 = 10 * 60;

/// New TCP connections per source before the firewall meter drops more.
pub const CONNECTIONS_PER_MINUTE: u32 = 30;
pub const CONNECTION_BURST: u32 = 30;

/// Remember at most this many sources between events.
pub const TRACKED_SOURCES: usize = 4096;

/// Tries for a router's proof of its key on one connection; more failures
/// wait for the next trust change or connection.
pub const PROBE_ATTEMPTS: u32 = 4;

/// A trusted network without a fingerprint is recorded when seen twice, on
/// separate connections, at least this far apart.
pub const SIGHTING_GAP_SECS: u64 = 10 * 60;

/// A router's proof of its key counts this long before it is asked again.
pub const REPROBE_SECS: u64 = 30 * 60;
