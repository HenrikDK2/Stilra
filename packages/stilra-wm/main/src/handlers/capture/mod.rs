//! The capture protocols live in `wm-capture-proto`; their tests need the whole compositor.

mod image_copy_capture {
    mod frame_dispatch {
        mod tests;
    }
    mod cursor {
        mod tests;
    }
    mod tests;
}
mod share {
    mod pool {
        mod tests;
    }
    mod session {
        mod tests;
    }
    mod tests;
}
