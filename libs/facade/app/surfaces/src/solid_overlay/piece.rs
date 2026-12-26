//! Wayland children that form a solid backdrop around the content buffer.
use crate::wl::wayland_client::protocol::{
    wl_buffer::WlBuffer, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use crate::wl::wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use stilra_ui::Rect;

pub(super) struct Child {
    pub(super) role: WlSubsurface,
    pub(super) surface: WlSurface,
}

impl Drop for Child {
    fn drop(&mut self) {
        self.role.destroy();
        self.surface.destroy();
    }
}

pub(super) struct Piece {
    pub(super) child: Child,
    pub(super) viewport: WpViewport,
    pub(super) rect: Option<Rect>,
}

impl Piece {
    pub(super) fn place(&mut self, rect: Rect, color: &WlBuffer) {
        let next = (!rect.is_empty()).then_some(rect);

        if self.rect == next {
            return;
        }

        let surface = &self.child.surface;

        if let Some(rect) = next {
            self.child.role.set_position(rect.x, rect.y);
            self.viewport.set_destination(rect.width, rect.height);
            surface.attach(Some(color), 0, 0);
            surface.damage(0, 0, rect.width, rect.height);
        } else {
            surface.attach(None, 0, 0);
        }

        surface.commit();
        self.rect = next;
    }
}

impl Drop for Piece {
    fn drop(&mut self) {
        self.viewport.destroy();
    }
}
