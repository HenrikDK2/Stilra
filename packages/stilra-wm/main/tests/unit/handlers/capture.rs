//! The capture protocols live in `wm-capture-proto`; their tests need the whole compositor.

pub(crate) mod image_copy_capture {
    pub(crate) mod frame_dispatch {
        pub(crate) mod tests;
    }
    pub(crate) mod cursor {
        pub(crate) mod tests;
    }
    pub(crate) mod tests;
}
pub(crate) mod share {
    pub(crate) mod pool {
        pub(crate) mod tests;
    }
    pub(crate) mod session {
        pub(crate) mod tests;
    }
    pub(crate) mod tests;
}
