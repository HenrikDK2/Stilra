//! Full-output picker overlays with exclusive keyboard focus.
use stilra_app::NamedView;
use stilra_wlclient::{
    LayerSurface,
    layer::{Anchor, KeyboardInteractivity, Layer},
};

use stilra_ui::Rgba;
use wayland_client::protocol::wl_output::WlOutput;

use super::host::Link;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picker,
    Region,
    Color,
    Consent,
    Bind,
    Access,
}

pub type Surface = NamedView<Kind>;

impl Link {
    pub(super) fn overlay(
        &self,
        kind: Kind,
        output: Option<&WlOutput>,
        scrim: Option<Rgba>,
    ) -> Option<Surface> {
        let globals = &self.state.globals;
        let queue = self.queue.handle();
        let mut builder = LayerSurface::builder(Layer::Overlay)
            .namespace(if kind == Kind::Access {
                "wm-access"
            } else {
                "wm-share"
            })
            .anchor(Anchor::all())
            .exclusive_zone(-1)
            .keyboard(KeyboardInteractivity::Exclusive);

        if let Some(output) = output {
            builder = builder.output(output);
        }

        let compositor = globals.compositor.as_ref()?;
        let role = builder.build_keyed(compositor, globals.shell.as_ref()?, &queue, kind);
        let view = Surface::with_slots(kind, role, &globals.scaling, &queue, 1);

        Some(if let Some(scrim) = scrim {
            view.with_solid_backdrop(
                &globals.solid,
                compositor,
                scrim.premultiplied_argb(),
                &queue,
            )
        } else {
            view
        })
    }
}

/// Sends queued requests. A full socket is normal (the next flush retries);
/// anything else means the overlay connection is gone, so say so.
pub(crate) fn flush(connection: &wayland_client::Connection) {
    if let Err(error) = connection.flush()
        && !matches!(&error, wayland_client::backend::WaylandError::Io(io) if io.kind() == std::io::ErrorKind::WouldBlock)
    {
        stilra_log::warn!("portal-picker", error = error, "wayland flush failed");
    }
}
