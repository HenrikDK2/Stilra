use super::*;

impl Dispatch<windows::ExtForeignToplevelListV1, ()> for Events {
    fn event(
        state: &mut Self,
        _: &windows::ExtForeignToplevelListV1,
        event: windows::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let windows::Event::Toplevel { toplevel } = event {
            state.windows.push((toplevel, String::new()));
        }
    }

    event_created_child!(Events, windows::ExtForeignToplevelListV1, [
        windows::EVT_TOPLEVEL_OPCODE => (window::ExtForeignToplevelHandleV1, ())
    ]);
}

impl Dispatch<window::ExtForeignToplevelHandleV1, ()> for Events {
    fn event(
        state: &mut Self,
        handle: &window::ExtForeignToplevelHandleV1,
        event: window::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            window::Event::Identifier { identifier } => {
                if let Some((_, id)) = state
                    .windows
                    .iter_mut()
                    .find(|(window, _)| window == handle)
                {
                    *id = identifier;
                }
            }
            window::Event::Closed => {
                state.windows.retain(|(window, _)| window != handle);
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for Events {
    fn event(
        state: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        event: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let constraints = &mut state.constraints;

        match event {
            session::Event::BufferSize { width, height } => {
                if width > 0
                    && height > 0
                    && width <= i32::MAX as u32 / 4
                    && height <= i32::MAX as u32
                {
                    constraints.size = Some(Size::new(width, height));
                }
            }
            session::Event::ShmFormat {
                format: WEnum::Value(wl_shm::Format::Xrgb8888),
            } => {
                constraints.xrgb = true;
            }
            session::Event::Done => constraints.done = true,
            session::Event::Stopped => {
                constraints.done = true;
                constraints.stopped = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<frame::ExtImageCopyCaptureFrameV1, ()> for Events {
    fn event(
        state: &mut Self,
        _: &frame::ExtImageCopyCaptureFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Ready => state.ready = Some(true),
            frame::Event::Failed { .. } => state.ready = Some(false),
            _ => {}
        }
    }
}
