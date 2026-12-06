use crate::{
    DamageSurface, DesktopShell, Size,
    ui::{Damage, IconKind, Rect, Widgets, widgets::drag_icon},
    wl::{
        BufferData, Error, FrameTicket,
        wayland_client::{
            Dispatch,
            protocol::{
                wl_buffer::WlBuffer, wl_callback::WlCallback, wl_shm_pool::WlShmPool,
                wl_surface::WlSurface,
            },
        },
    },
};

use std::sync::Arc;

/// An owned surface for the icon argument of a Wayland drag.
///
/// ```ignore
/// let mut icon = DragIcon::new(&shell, IconKind::File, paths.len());
/// device.start_drag(Some(&source), origin, Some(icon.surface()), serial);
/// icon.paint(&shell, widgets, "")?;
/// ```
pub struct DragIcon {
    surface: WlSurface,
    target: DamageSurface,
    icon: IconKind,
    count: usize,
    painted: Option<&'static str>,
}

impl DragIcon {
    pub fn new<D: Dispatch<WlSurface, ()> + 'static>(
        shell: &DesktopShell<D>,
        icon: IconKind,
        count: usize,
    ) -> Self {
        Self {
            surface: shell.compositor.create_surface(&shell.queue, ()),
            target: DamageSurface::new(None),
            icon,
            count,
            painted: None,
        }
    }

    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }

    pub fn paint<D>(
        &mut self,
        shell: &DesktopShell<D>,
        widgets: Widgets<'_>,
        action: &'static str,
    ) -> Result<(), Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        if self.painted == Some(action) {
            return Ok(());
        }

        let size = Size::new(74, 73);
        let mut damage = Damage::default();
        damage.add(Rect::new(0, 0, 74, 73));

        if self
            .target
            .paint_widgets(
                (&self.surface, size),
                (&shell.shm, &shell.queue),
                &mut damage,
                widgets,
                |brush| drag_icon(brush, self.icon, self.count, action),
            )?
            .is_some()
        {
            self.painted = Some(action);
        }

        Ok(())
    }
}

impl Drop for DragIcon {
    fn drop(&mut self) {
        self.surface.destroy();
    }
}
