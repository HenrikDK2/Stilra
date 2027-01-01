//! Importing client buffers and binding what a surface shows.
use super::*;

pub(in crate::render::gpu) trait ImportsSample {
    /// Imports `buffer` on first use, and a Y'CbCr buffer again when its
    /// conversion `key` changed. Returns whether the renderer samples it.
    fn sample(
        &mut self,
        canvas: &Canvas,
        buffer: (&WlBuffer, &Image),
        surface: u32,
        key: Option<Key>,
    ) -> bool;
    /// Moves import outcomes since the last compose to `trace`.
    fn begin_compose(&mut self, trace: &mut Trace);
    /// Binds the import `surface` shows for this frame. Returns false when it
    /// shows no imported buffer and needs an uploaded texture. A converted
    /// surface redraws its SDR shadow when `refresh` (new damage or path) says so.
    fn bind(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        bind: Bind,
    ) -> std::io::Result<bool>;
}

impl ImportsSample for Imports {
    fn sample(
        &mut self,
        canvas: &Canvas,
        (buffer, image): (&WlBuffer, &Image),
        surface: u32,
        key: Option<Key>,
    ) -> bool {
        if let Some((texture, held)) = self.buffers.get(buffer)
            && *held == key
        {
            let sampled = texture.is_some();
            if sampled {
                stilra_trace::profile::instant!("surface-cached-import", [surface.into(), 0, 0, 0]);
            }

            self.touch(buffer, stilra_sys::time::monotonic_ns());
            return sampled;
        }

        if stilra_trace::profile::enabled() && self.buffers.contains_key(buffer) {
            stilra_trace::profile::instant!("surface-reimport", [surface.into(), 0, 0, 0]);
        }

        let _import = stilra_trace::profile::span!("surface-import", [surface.into(), 0, 0, 0]);
        let texture = lost::check(lost::Point::Import)
            .and_then(|_| import(canvas, image, key))
            .map_err(|error| self.lost |= lost::is_lost(&error))
            .ok();

        let event = if texture.is_some() {
            "dmabuf-gpu-texture"
        } else {
            "dmabuf-gpu-texture-failed"
        };

        self.events.push((event, surface));

        if texture.is_none() {
            stilra_trace::profile::instant!("surface-import-failed", [surface.into(), 0, 0, 0]);
        }

        let sampled = texture.is_some();
        self.buffers.insert(buffer.clone(), (texture, key));
        self.note_import(buffer, stilra_sys::time::monotonic_ns());

        sampled
    }

    fn begin_compose(&mut self, trace: &mut Trace) {
        self.composed = true;

        for (event, surface) in self.events.drain(..) {
            trace.push(Event::Number(event, surface.into()));
        }
    }

    fn bind(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        bind: Bind,
    ) -> std::io::Result<bool> {
        let Some(&mode) = self.stale.get(&surface.id) else {
            return Ok(false);
        };

        // A resampled surface shows its physical-size pixels, not the buffer.
        let Some(buffer) = surface
            .dma
            .current
            .as_ref()
            .filter(|_| !surface.scaling.resample)
        else {
            return Ok(false);
        };

        // Re-import on workspace reveal if the GPU texture was evicted while hidden.
        if !self.buffers.contains_key(buffer)
            && let Some(image) = buffer.data::<Image>()
            && !image.inverted
            && (image.yuv.is_none() || image.format[2] != b'3')
        {
            let key = surface.current_key(image);
            self.sample(uploads.canvas(), (buffer, image), surface.id, key);
            if self.lost {
                return Err(lost::import_error());
            }
        }

        let Some((Some(texture), _)) = self.buffers.get(buffer) else {
            return Ok(false);
        };

        let writes = match surface.shown_acquire() {
            ShownAcquire::Implicit => WriteFence::Implicit,
            ShownAcquire::Signaled => WriteFence::Explicit(None),
            ShownAcquire::Fence(fence) => WriteFence::Explicit(Some(fence)),
        };

        let crop = surface.scaling.placement.map(|placement| {
            let (x, y, width, height) = placement.crop;
            [x, y, width, height]
        });

        // A scaled buffer is filtered, as the CPU path does. A cropped one keeps its texels,
        // and `Gain` filters in its shader.
        let linear = mode == Sampling::Convert
            && surface.scaling.placement.is_some_and(|placement| {
                placement.physical != (placement.crop.2, placement.crop.3)
            });
        let (id, signal_gain, crop) = match mode {
            Sampling::Gain(gain) => (surface.id, gain, crop),
            // The shadow and the output-space image place the buffer (`converted_area`).
            Sampling::Convert => (super::super::hdr::native_texture(surface.id), 1., None),
        };

        uploads.dmabuf(
            id,
            texture,
            DmabufDraw {
                alpha: bind.alpha,
                signal_gain,
                writes,
                crop,
                linear,
            },
        )?;

        if mode == Sampling::Convert {
            shadow::draw(uploads, surface, bind, &mut self.shadows)?;
            self.record_read(uploads, surface, bind.white)?;
        }

        stilra_trace::profile::instant!("surface-zero-copy", [surface.id.into(), 0, 0, 0]);
        Ok(true)
    }
}

fn import(canvas: &Canvas, image: &Image, key: Option<Key>) -> std::io::Result<DmabufTexture> {
    let planes: Vec<Plane<'_>> = image
        .memory_planes()
        .map(|(fd, offset, stride)| Plane {
            fd,
            offset: offset.into(),
            stride,
        })
        .collect();

    let size = ImageSize {
        width: image.width as u32,
        height: image.height as u32,
    };

    let format = copier::format(image.format);

    if let Some(key) = key.filter(|key| key.siting().y == stilra_color::ChromaOffset::End) {
        return canvas.import_bottom_sited(size, format, image.modifier, &planes, key.vulkan());
    }

    let ycbcr = key.map(Key::vulkan);

    canvas.import_dmabuf(size, format, image.modifier, &planes, ycbcr)
}
