//! Host-imported framebuffers. Buffer releases govern reuse independently of frame callbacks.
use super::*;
use stilra_sys::vk::{Format, ScanoutImage};
use wayland_client::globals::GlobalList;
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dma,
};

const COUNT: usize = 3;
const XR30: u32 = u32::from_le_bytes(*b"XR30");
const XR24: u32 = u32::from_le_bytes(*b"XR24");

#[derive(Default)]
pub(super) struct Imports {
    formats: Vec<(u32, u64)>,
    buffers: [Option<wl_buffer::WlBuffer>; COUNT],
    busy: [bool; COUNT],
    failed: bool,
    generation: usize,
}

impl Imports {
    fn reset(&mut self) {
        for buffer in self.buffers.iter_mut().filter_map(Option::take) {
            buffer.destroy();
        }

        self.busy.fill(false);
        self.failed = false;
        self.generation += 1;
    }
}

struct Target {
    image: ScanoutImage,
    stale: Damage,
}

pub(super) struct Scanout {
    dma: dma::ZwpLinuxDmabufV1,
    color: Option<color::Description>,
    targets: Vec<Target>,
    tagged: bool,
}

impl Scanout {
    pub(super) fn new(
        globals: &GlobalList,
        wl: &wl_surface::WlSurface,
        queue: &mut EventQueue<State>,
        state: &mut State,
    ) -> Result<Option<Self>> {
        if state.gpu.is_none() {
            return Ok(None);
        }

        let Ok(dma) = globals.bind::<dma::ZwpLinuxDmabufV1, _, _>(&queue.handle(), 3..=3, ())
        else {
            return Ok(None);
        };
        queue.roundtrip(state)?;

        let color = if state.output_color.is_some() {
            let Some(color) = color::Description::create(globals, wl, queue, state)? else {
                dma.destroy();
                return Ok(None);
            };

            Some(color)
        } else {
            None
        };
        Ok(Some(Self {
            dma,
            color,
            targets: Vec::new(),
            tagged: false,
        }))
    }

    pub(super) fn reset(&mut self, state: &mut State) {
        state.host.imports.reset();
        self.targets.clear();
    }

    fn allocate(&mut self, state: &mut State, queue: &QueueHandle<State>) -> io::Result<()> {
        let (format, fourcc) = if self.color.is_some() {
            (Format::XR30, XR30)
        } else {
            (Format::XR24, XR24)
        };
        let imports = &state.host.imports;
        let modifiers: Vec<_> = imports
            .formats
            .iter()
            .filter_map(|&(code, modifier)| (code == fourcc).then_some(modifier))
            .collect();
        let gpu = state.gpu.as_mut().expect("renderer selected");
        let images = gpu.nested_targets((state.w, state.h), format, &modifiers, COUNT)?;

        for (index, image) in images.into_iter().enumerate() {
            let params = self.dma.create_params(queue, (imports.generation, index));

            for (plane, &(offset, stride)) in image.planes.iter().enumerate() {
                params.add(
                    image.fd.as_fd(),
                    plane as u32,
                    offset,
                    stride,
                    (image.modifier >> 32) as u32,
                    image.modifier as u32,
                );
            }

            params.create(state.w, state.h, fourcc, params::Flags::empty());
            let mut damage = Damage::new(state.w, state.h);
            damage.add(state.bounds());
            self.targets.push(Target {
                image,
                stale: damage,
            });
        }

        Ok(())
    }

    pub(super) fn draw(
        &mut self,
        state: &mut State,
        wl: &wl_surface::WlSurface,
        queue: &QueueHandle<State>,
        captured: bool,
    ) -> bool {
        let gpu = !captured && state.nested_can_draw() && !state.host.imports.failed;

        if gpu
            && self.targets.is_empty()
            && let Err(error) = self.allocate(state, queue)
        {
            stilra_log::warn!("app", "nested: GPU targets unavailable ({error})");
            state.host.imports.failed = true;
        }

        let mut selected = None;

        for (index, target) in self.targets.iter_mut().enumerate() {
            for rect in state.dirty.iter() {
                target.stale.add(rect);
            }

            if gpu
                && !state.host.imports.failed
                && !state.host.imports.busy[index]
                && state.host.imports.buffers[index].is_some()
                && selected.is_none()
            {
                selected = Some(index);
            }
        }

        if let Some(index) = selected {
            let target = &mut self.targets[index];

            for rect in target.stale.iter() {
                state.dirty.add(rect);
            }

            if state.nested_gpu_draw(index, target.image.fd.as_fd()) {
                for rect in state.dirty.iter() {
                    damage_host_buffer(wl, rect);
                }

                wl.attach(state.host.imports.buffers[index].as_ref(), 0, 0);
                state.host.imports.busy[index] = true;
                state.dirty.clear();
                target.stale.clear();
                self.tag(true);
                return true;
            }

            self.reset(state);
        }

        if state.host.imports.failed
            && state.host.color.pq_shm.is_none()
            && state.output_color.take().is_some()
        {
            self.tag(false);
            self.color = None;
            state.set_output_color(Default::default());
            state.dirty.add(state.bounds());
        }

        false
    }

    pub(super) fn tag(&mut self, enabled: bool) {
        if let Some(color) = &self.color
            && self.tagged != enabled
        {
            color.apply(enabled);
            self.tagged = enabled;
        }
    }
}

events!(dma::ZwpLinuxDmabufV1, (), |s, _o, event, _d, _q| {
    if let dma::Event::Modifier {
        format,
        modifier_hi,
        modifier_lo,
    } = event
        && matches!(format, XR24 | XR30)
    {
        s.host.imports.formats.push((
            format,
            u64::from(modifier_hi) << 32 | u64::from(modifier_lo),
        ));
    }
});

impl Dispatch<params::ZwpLinuxBufferParamsV1, (usize, usize)> for State {
    fn event(
        state: &mut Self,
        params: &params::ZwpLinuxBufferParamsV1,
        event: params::Event,
        &(generation, index): &(usize, usize),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let imports = &mut state.host.imports;

        match event {
            params::Event::Created { buffer } if generation == imports.generation => {
                imports.buffers[index] = Some(buffer);
                state.dirty.add(state.bounds());
            }
            params::Event::Created { buffer } => buffer.destroy(),
            params::Event::Failed if generation == imports.generation => imports.failed = true,
            _ => {}
        }

        params.destroy();
    }
    wayland_client::event_created_child!(
        State, params::ZwpLinuxBufferParamsV1, [0 => (wl_buffer::WlBuffer, ())]
    );
}

events!(wl_buffer::WlBuffer, (), |s, buffer, _e, _d, _q| {
    let imports = &mut s.host.imports;

    if let Some(index) = imports
        .buffers
        .iter()
        .position(|slot| slot.as_ref() == Some(buffer))
    {
        imports.busy[index] = false;
    }
});
