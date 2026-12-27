//! Network snapshot values independent of the system bus.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Link {
    Vpn,
    Internet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Connectivity {
    Disabled,
    Connecting,
    Offline,
    Online,
}

#[derive(Debug)]
pub enum LinkEvent {
    Reset,
    /// End of initial snapshot, including signals queued during GetManagedObjects.
    Ready,
    Connectivity {
        state: Connectivity,
        wireless: bool,
    },
    Active {
        path: String,
        link: Link,
        connected: bool,
    },
    Removed(String),
    Manual(Link, Option<String>),
    Failed(Link),
}
