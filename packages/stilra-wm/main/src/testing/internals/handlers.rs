//! Re-exports from `crate::handlers` for the unit tests.
pub mod cleanup {
    pub use crate::handlers::cleanup::LifecycleCleanupState;
}
pub mod pass {
    pub use crate::handlers::pass::PassState;
}
pub mod role {
    pub use crate::handlers::role::RoleState;
}
pub mod selection {
    pub mod dnd {
        pub use crate::handlers::selection::dnd::DndState;
    }
    pub mod dnd_grab {
        pub use crate::handlers::selection::dnd_grab::DndGrabState;
    }
}
pub mod session {
    pub mod session_lock {
        pub use crate::handlers::session::session_lock::session_changed;
        pub use crate::handlers::session::session_lock::take_lock;
        pub use crate::handlers::session::session_lock::unlock_from;
        pub mod recovery {
            pub use crate::handlers::session::session_lock::recovery::SessionLockRecoveryState;
        }
        pub mod surface {
            pub use crate::handlers::session::session_lock::surface::attach_lock_surface;
        }
    }
}
pub mod shell {
    pub mod activation {
        pub use crate::handlers::shell::activation::ActivationState;
    }
}
pub mod test_control {
    pub use crate::handlers::test_control::matches;
    pub mod capture {
        pub use crate::handlers::test_control::capture::capture;
        pub use crate::handlers::test_control::capture::capture_after;
    }
}
