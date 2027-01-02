//! Re-exports from `crate::handlers` for the unit tests.
pub mod cleanup {
    pub use crate::handlers::cleanup::LifecycleCleanupState;
}
pub mod desktop {
    pub mod panel {
        pub mod peek {
            pub use crate::handlers::desktop::panel::peek::toplevel_key;
        }
    }
}
pub mod pass {
    pub use crate::handlers::pass::PassState;
}
pub mod role {
    pub use crate::handlers::role::RoleState;
}
pub mod seat {
    pub mod input_method {
        pub mod grab {
            pub use crate::handlers::seat::input_method::grab::ImeGrab;
            pub use crate::handlers::seat::input_method::grab::ImeGrabBind;
            pub use crate::handlers::seat::input_method::grab::live;
        }
    }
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
        pub mod presented {
            pub use crate::handlers::session::session_lock::presented::announce_lock;
            pub use crate::handlers::session::session_lock::presented::display_unlit;
            pub use crate::handlers::session::session_lock::presented::reset_lock_presentation;
        }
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
    pub mod foreign_toplevel {
        pub use crate::handlers::shell::foreign_toplevel::ForeignToplevelState;
        pub mod events {
            pub use crate::handlers::shell::foreign_toplevel::events::listed;
            pub use crate::handlers::shell::foreign_toplevel::events::update_entry;
        }
        pub mod requests {
            pub use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState;
        }
    }
    pub mod toplevel {
        pub use crate::handlers::shell::toplevel::OfToplevel;
        pub use crate::handlers::shell::toplevel::Toplevel;
    }
    pub mod xdg_dialog {
        pub use crate::handlers::shell::xdg_dialog::DialogState;
    }
    pub mod xdg_shell {
        pub mod popup {
            pub use crate::handlers::shell::xdg_shell::popup::PopupState;
        }
    }
}
pub mod test_control {
    pub use crate::handlers::test_control::matches;
    pub mod capture {
        pub use crate::handlers::test_control::capture::capture;
        pub use crate::handlers::test_control::capture::capture_after;
    }
}
