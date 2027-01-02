//! Re-exports from `crate::input` for the unit tests.
pub mod commands {
    pub use crate::input::commands::ActionState;
}
pub mod focus {
    pub use crate::input::focus::FocusStateApi;
}
pub mod input_devices {
    pub mod apply {
        pub use crate::input::input_devices::apply::DeviceApplyState;
    }
    pub mod lifecycle {
        pub use crate::input::input_devices::lifecycle::DeviceLifecycleState;
    }
    pub mod touch {
        pub use crate::input::input_devices::touch::TouchState;
    }
}
pub mod key_delivery {
    pub use crate::input::key_delivery::KeyDeliveryState;
}
pub mod keymap {
    pub use crate::input::keymap::KeymapState;
    pub use crate::input::keymap::KeymapStateApi;
    pub use crate::input::keymap::KeymapStateParent;
}
pub mod keys {
    pub use crate::input::keys::KeyEntryState;
}
pub mod layouts {
    pub use crate::input::layouts::LayoutState;
}
pub mod ownership {
    pub use crate::input::ownership::OwnershipState;
    pub use crate::input::ownership::OwnershipStateApi;
    pub use crate::input::ownership::expires;
    pub use crate::input::ownership::source_expires;
}
pub mod pointer {
    pub mod button {
        pub use crate::input::pointer::button::DragButtonState;
    }
    pub mod motion {
        pub use crate::input::pointer::motion::PointerMotionState;
    }
}
pub mod pointer_gestures {
    pub use crate::input::pointer_gestures::GestureDeliveryState;
}
pub mod virtual_input {
    pub use crate::input::virtual_input::MAX_VIRTUAL_KEYMAP_BYTES;
    pub use crate::input::virtual_input::VirtualInputState;
    pub use crate::input::virtual_input::copy_sealed_keymap;
}
