use crate::{
    DamageSurface, DesktopShell, Size,
    ui::{
        Damage, IconKind, Rect, Widgets,
        widgets::{ItemPreview, drag_icon},
    },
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
/// let mut icon = DragIcon::from_preview(&shell, preview, paths.len());
/// device.start_drag(Some(&source), origin, Some(icon.surface()), serial);
/// icon.paint(&shell, widgets, "")?;
/// ```
pub struct DragIcon {
    surface: WlSurface,
    target: DamageSurface,
    artwork: Artwork,
    count: usize,
    painted: Option<&'static str>,
}

enum Artwork {
    Image((usize, usize), Box<[u32]>),
    Film((usize, usize), Box<[u32]>),
    Glyph(Box<str>, bool),
    Icon(IconKind, bool),
    FileIcon(Box<str>, IconKind),
}

impl Artwork {
    fn preview(&self) -> ItemPreview<'_> {
        match self {
            Self::Film(size, pixels) => ItemPreview::Film(*size, pixels),
            Self::Image(size, pixels) => ItemPreview::Image(*size, pixels),
            Self::Glyph(glyph, accent) => ItemPreview::Glyph(glyph, *accent),
            Self::Icon(kind, accent) => ItemPreview::Icon(*kind, *accent),
            Self::FileIcon(name, fallback) => ItemPreview::FileIcon(name, *fallback),
        }
    }
}

impl DragIcon {
    pub fn new<D: Dispatch<WlSurface, ()> + 'static>(
        shell: &DesktopShell<D>,
        icon: IconKind,
        count: usize,
    ) -> Self {
        Self::from_preview(shell, ItemPreview::Icon(icon, true), count)
    }

    /// Keep a snapshot of view artwork for the lifetime of a drag.
    pub fn from_preview<D: Dispatch<WlSurface, ()> + 'static>(
        shell: &DesktopShell<D>,
        preview: ItemPreview<'_>,
        count: usize,
    ) -> Self {
        let artwork = Artwork::from(preview);
        Self {
            surface: shell.compositor.create_surface(&shell.queue, ()),
            target: DamageSurface::new(None),
            artwork,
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
                |brush| drag_icon(brush, self.artwork.preview(), self.count, action),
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

#[test]
fn owned_drag_snapshot_preserves_film() {
    let pixel = [0xff112233];
    let film = Artwork::from(ItemPreview::Film((1, 1), &pixel));
    let image = Artwork::from(ItemPreview::Image((1, 1), &pixel));
    assert!(matches!(
        film.preview(),
        ItemPreview::Film((1, 1), &[0xff112233])
    ));
    assert!(matches!(
        image.preview(),
        ItemPreview::Image((1, 1), &[0xff112233])
    ));
}

impl From<ItemPreview<'_>> for Artwork {
    fn from(preview: ItemPreview<'_>) -> Self {
        match preview {
            ItemPreview::Film(size, pixels) => Artwork::Film(size, pixels.into()),
            ItemPreview::Image(size, pixels) => Artwork::Image(size, pixels.into()),
            ItemPreview::Glyph(glyph, accent) => Artwork::Glyph(glyph.into(), accent),
            ItemPreview::Icon(kind, accent) => Artwork::Icon(kind, accent),
            ItemPreview::FileIcon(name, fallback) => Artwork::FileIcon(name.into(), fallback),
        }
    }
}
