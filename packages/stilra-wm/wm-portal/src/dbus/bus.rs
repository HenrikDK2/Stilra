//! Portal policy for outgoing D-Bus calls.

/// What a pending method call's reply is for.
#[derive(Debug)]
pub enum Awaiting {
    Environment(crate::environment::Step),
    ShortcutOwner(u64),
    Scope {
        unit: String,
    },
    Revoke(crate::revoke::Step),
    /// Reply carries nothing the portal acts on (AddMatch).
    Nothing,
}

pub type Bus = stilra_dbus::ReplyBus<Awaiting>;
