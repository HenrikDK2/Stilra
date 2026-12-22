//! One independently scaled, paced layer view per output.
mod frame;

#[cfg(feature = "ui")]
pub(crate) use frame::pixel_buffer;
use std::collections::BTreeMap;

use crate::wl::*;
use layer::{LayerBuilder, ZwlrLayerShellV1, ZwlrLayerSurfaceV1};
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_compositor::WlCompositor,
        wl_output::WlOutput,
        wl_region::WlRegion,
        wl_shm::{Format, WlShm},
        wl_surface::WlSurface,
    },
};

use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::WpFractionalScaleV1,
    },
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

    /// Limits the views to the outputs `wanted` accepts: adds missing ones and returns the
    /// others, for the caller to [`remove`](Self::remove).
    pub fn choose(&mut self, wanted: impl Fn(&Output) -> bool) -> Vec<OutputId> {
        let missing: Vec<_> = self
            .outputs
            .iter()
            .filter(|output| {
                output.announced() && wanted(output) && !self.screens.contains_key(&output.id())
            })
            .map(Output::id)
            .collect();

        for id in missing {
            self.changed(id);
        }

        self.screens
            .keys()
            .copied()
            .filter(|&id| self.outputs.get(id).is_some_and(|output| !wanted(output)))
            .collect()
    }

    /// Destroy the visible roles and recreate them on the next update.
    pub fn hide(&mut self) {
        for entry in self.screens.values_mut() {
            entry.surface = None;
            entry.logical = Size::default();
            entry.reset();
        }
    }

    /// Release spare compositor-released SHM slots on every output, keeping at most one per surface.
    pub fn trim_released(&mut self) {
        // PERF: drop spare released SHM buffers after drawers/popups close or on idle ticks.
        for entry in self.screens.values_mut() {
            if let Some((_, target)) = &mut entry.surface {
                target.trim_released();
            }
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
