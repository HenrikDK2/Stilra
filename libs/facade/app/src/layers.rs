//! One independently scaled, paced layer view per output.
use std::{collections::BTreeMap, sync::Arc};

use crate::{OutputMemory, wl::*};
use layer::{LayerBuilder, ZwlrLayerShellV1, ZwlrLayerSurfaceV1};
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_callback::WlCallback,
        wl_compositor::WlCompositor,
        wl_output::WlOutput,
        wl_region::WlRegion,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};

use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::WpFractionalScaleV1,
    },
    single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

/// State local to one output. Reset size-dependent policy after reconfiguration.
pub trait OutputModel: Default {
    type History: Default;
    fn reset(&mut self);
}

struct Entry<V: OutputModel> {
    model: V,
    logical: Size,
    scale: Scale,
    surface: Option<(LayerSurface, BufferedSurface<V::History>)>,
}

impl<V: OutputModel> Entry<V> {
    fn reset(&mut self) {
        self.model.reset();

        if let Some((_, target)) = &mut self.surface {
            target.reset();
        }
    }
}

/// Output discovery, role lifetime, scale, frame clock and per-slot paint history.
/// Use [`crate::layer_views!`] to receive Wayland events.
pub struct LayerViews<V: OutputModel> {
    outputs: Outputs,
    compositor: WlCompositor,
    shell: ZwlrLayerShellV1,
    scaling: Scaling,
    shm: WlShm,
    format: Format,
    screens: BTreeMap<OutputId, Entry<V>>,
}

impl<V: OutputModel> LayerViews<V> {
    pub fn bind<D>(globals: &Globals, queue: &QueueHandle<D>) -> Result<Self, Error>
    where
        D: Dispatch<WlOutput, OutputId>
            + Dispatch<WlCompositor, ()>
            + Dispatch<WlShm, ()>
            + Dispatch<ZwlrLayerShellV1, ()>
            + Dispatch<WpFractionalScaleManagerV1, ()>
            + Dispatch<WpViewporter, ()>
            + 'static,
    {
        Self::bind_format(globals, queue, Format::Xrgb8888)
    }

    /// Select the format of every view, including views added after startup.
    pub fn bind_format<D>(
        globals: &Globals,
        queue: &QueueHandle<D>,
        format: Format,
    ) -> Result<Self, Error>
    where
        D: Dispatch<WlOutput, OutputId>
            + Dispatch<WlCompositor, ()>
            + Dispatch<WlShm, ()>
            + Dispatch<ZwlrLayerShellV1, ()>
            + Dispatch<WpFractionalScaleManagerV1, ()>
            + Dispatch<WpViewporter, ()>
            + 'static,
    {
        Ok(Self {
            format,
            outputs: Outputs::new(globals, queue),
            compositor: globals.bind(queue, 4)?,
            shell: globals.bind(queue, 4)?,
            shm: globals.bind(queue, 1)?,
            scaling: Scaling::bind(globals, queue),
            screens: BTreeMap::new(),
        })
    }

    pub fn get_mut(&mut self, id: OutputId) -> Option<&mut V> {
        self.screens.get_mut(&id).map(|screen| &mut screen.model)
    }

    /// Borrow each output's model in output ID order.
    pub fn iter(&self) -> impl Iterator<Item = (OutputId, &V)> {
        self.screens.iter().map(|(&id, entry)| (id, &entry.model))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (OutputId, &mut V)> {
        self.screens
            .iter_mut()
            .map(|(&id, entry)| (id, &mut entry.model))
    }

    pub fn layer(&self, id: OutputId) -> Option<&LayerSurface> {
        self.screens
            .get(&id)?
            .surface
            .as_ref()
            .map(|(layer, _)| layer)
    }

    /// Look up the output behind a view.
    pub fn output(&self, id: OutputId) -> Option<&Output> {
        self.outputs.get(id)
    }

    /// Destroy the visible roles and recreate them on the next update.
    pub fn hide(&mut self) {
        for entry in self.screens.values_mut() {
            entry.surface = None;
            entry.logical = Size::default();
            entry.reset();
        }
    }

    /// Update configured views in output order. Create roles on first use.
    pub fn update<D, E>(
        &mut self,
        queue: &QueueHandle<D>,
        role: impl Fn(&Output) -> LayerBuilder<'_>,
        mut update: impl FnMut(&Output, &mut V, ViewFrame<'_, D, V::History>) -> Result<(), E>,
    ) -> Result<(), E>
    where
        D: LayerHandler<Key = OutputId>
            + ScaleHandler
            + Dispatch<WlSurface, ()>
            + Dispatch<WlRegion, ()>
            + Dispatch<ZwlrLayerSurfaceV1, LayerData<OutputId>>
            + Dispatch<WpFractionalScaleV1, scale::ScaleData<<D as ScaleHandler>::Key>>
            + Dispatch<WpViewport, ()>,
        <D as ScaleHandler>::Key: From<OutputId>,
    {
        for (&id, entry) in &mut self.screens {
            let Some(output) = self.outputs.get(id) else {
                continue;
            };

            let (layer, target) = entry.surface.get_or_insert_with(|| {
                let layer = role(output).output(output.wl_output()).build(
                    &self.compositor,
                    &self.shell,
                    queue,
                    id,
                );
                let scale = SurfaceScale::new(&self.scaling, layer.surface(), queue, id.into());
                scale.set_fallback(Scale::from_integer(output.scale()));
                entry.scale = scale.scale();
                (
                    layer,
                    BufferedSurface::builder()
                        .format(self.format)
                        .scale(scale)
                        .build(),
                )
            });

            if !entry.logical.is_empty() {
                update(
                    output,
                    &mut entry.model,
                    ViewFrame {
                        logical: entry.logical,
                        has_viewport: self.scaling.is_fractional(),
                        layer,
                        target,
                        queue,
                        shm: &self.shm,
                    },
                )?;
            }
        }

        Ok(())
    }

    #[doc(hidden)]
    pub fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    #[doc(hidden)]
    pub fn changed(&mut self, id: OutputId) {
        let scale = Scale::from_integer(self.outputs.get(id).map_or(1, Output::scale));

        match self.screens.entry(id) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(Entry {
                    model: V::default(),
                    logical: Size::default(),
                    surface: None,
                    scale,
                });
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let entry = slot.get_mut();

                if let Some((_, target)) = &entry.surface {
                    target.set_fallback(scale);
                    entry.scale = target.scale();
                }

                entry.reset();
            }
        }
    }

    pub fn remove(&mut self, id: OutputId) -> Option<V> {
        self.screens.remove(&id).map(|entry| entry.model)
    }

    #[doc(hidden)]
    pub fn configure(&mut self, id: OutputId, size: Size) {
        // The compositor repeats a size only to ask for a new image after it lost its copy.
        if let Some(entry) = self.screens.get_mut(&id) {
            entry.logical = size;
            entry.reset();
        }
    }

    #[doc(hidden)]
    pub fn scaled(&mut self, id: OutputId) {
        if let Some(entry) = self.screens.get_mut(&id)
            && let Some((_, target)) = &entry.surface
            && target.scale() != entry.scale
        {
            entry.scale = target.scale();
            entry.reset();
        }
    }
}

/// Repaint opportunity for a configured view. Held slots skip the paint closure.
pub struct ViewFrame<'a, D, H> {
    logical: Size,
    has_viewport: bool,
    layer: &'a LayerSurface,
    target: &'a mut BufferedSurface<H>,
    queue: &'a QueueHandle<D>,
    shm: &'a WlShm,
}

impl<D, H: Default> ViewFrame<'_, D, H>
where
    D: Dispatch<WlBuffer, Arc<BufferData>>
        + Dispatch<WlShmPool, ()>
        + Dispatch<WlCallback, FrameTicket>
        + 'static,
{
    /// Configured surface extent in logical coordinates.
    pub fn logical_size(&self) -> Size {
        self.logical
    }

    /// Effective scale used to compute this frame's buffer dimensions.
    pub fn scale(&self) -> Scale {
        self.target.scale()
    }

    /// Buffer extent in physical pixels.
    pub fn size(&self) -> Size {
        self.target.physical(self.logical)
    }

    /// Present one frame. Return damage and whether the animation needs another frame.
    pub fn paint(
        &mut self,
        draw: impl FnOnce(&mut OutputMemory, &mut H) -> (SurfaceDamage, bool),
        before_commit: impl FnOnce(&WlSurface),
    ) -> Result<bool, Error> {
        self.paint_frame(
            |slot| {
                let (pixels, history) = slot.pixels();
                draw(pixels, history)
            },
            before_commit,
        )
    }

    /// Access all slot histories before drawing into the acquired slot.
    pub fn paint_frame(
        &mut self,
        draw: impl FnOnce(&mut BufferedFrame<'_, H, D>) -> (SurfaceDamage, bool),
        before_commit: impl FnOnce(&WlSurface),
    ) -> Result<bool, Error> {
        if !self.target.ready() {
            return Ok(false);
        }

        let Some(mut slot) =
            self.target
                .acquire(self.layer.surface(), self.logical, self.shm, self.queue)?
        else {
            return Ok(false);
        };
        let (damage, animated) = draw(&mut slot);
        slot.present_with(damage, animated, before_commit);
        Ok(true)
    }

    /// Present an opaque RGB fill using the layer's existing viewport. If
    /// unavailable, return false so the caller can paint its usual SHM frame.
    pub fn present_solid(
        &mut self,
        manager: &WpSinglePixelBufferManagerV1,
        rgb: u32,
        before_commit: impl FnOnce(&WlSurface),
    ) -> bool
    where
        D: Dispatch<WlBuffer, ()>,
    {
        if !self.has_viewport || !self.target.ready() {
            return false;
        }
        let Some(scale) = self.target.surface_scale_mut() else {
            return false;
        };
        let surface = self.layer.surface();
        let buffer = pixel_buffer(manager, rgb | 0xff00_0000, self.queue);
        scale.place(surface, self.logical);
        surface.attach(Some(&buffer), 0, 0);
        surface.damage(0, 0, i32::MAX, i32::MAX);
        before_commit(surface);
        surface.commit();
        buffer.destroy();
        true
    }

    pub fn free_memory(&mut self) {
        self.target.free_memory();
    }
}

pub(crate) fn pixel_buffer<D: Dispatch<WlBuffer, ()> + 'static>(
    manager: &WpSinglePixelBufferManagerV1,
    color: u32,
    queue: &QueueHandle<D>,
) -> WlBuffer {
    let [alpha, red, green, blue] = color
        .to_be_bytes()
        .map(|value| u32::from(value) * 0x0101_0101);

    manager.create_u32_rgba_buffer(red, green, blue, alpha, queue, ())
}
