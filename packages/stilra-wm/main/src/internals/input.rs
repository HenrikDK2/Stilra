//! Re-exports from `crate::input`.
pub mod input_devices {
    pub mod apply {
        pub use crate::input::input_devices::apply::DeviceApplyState;
    }
    pub mod source {
        pub use crate::input::input_devices::source::DeviceSourceState;
    }
}
pub mod keys {
    pub use crate::input::keys::KeyEntryState;
}
pub mod layouts {}
pub mod ownership {
    pub use crate::input::ownership::OwnershipStateApi;
}
pub mod pointer {
    pub mod coalesce {}
    pub mod motion {}
}
