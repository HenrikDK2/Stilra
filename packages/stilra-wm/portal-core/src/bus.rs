//! Portal policy for outgoing D-Bus calls.

/// What a pending method call's reply is for.
#[derive(Debug)]
pub enum Awaiting {
    Environment(EnvironmentStep),
    ShortcutOwner(u64),
    Scope {
        unit: String,
    },
    Revoke(RevokeStep),
    /// Reply carries nothing the portal acts on (AddMatch).
    Nothing,
}

pub type Bus = stilra_dbus::ReplyBus<Awaiting>;

/// Reply steps of the frontend restart check.
#[derive(Debug)]
pub enum EnvironmentStep {
    /// GetUnit: the frontend unit's object path.
    Unit,
    /// Properties.Get MainPID of the frontend service.
    MainPid,
    /// UpdateActivationEnvironment, SetEnvironment or TryRestartUnit.
    Done,
}

/// The revoked grant a PermissionStore reply belongs to.
#[derive(Clone, Debug)]
pub struct Revoked {
    pub id: String,
    pub app_key: String,
}

#[derive(Debug)]
pub enum RevokeStep {
    List(Revoked),
    Lookup { revoked: Revoked, token: String },
    Done,
}
