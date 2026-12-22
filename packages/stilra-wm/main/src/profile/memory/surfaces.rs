use super::gauges::Gauge;
use crate::state::Surface;
use wayland_server::Resource;

pub(super) fn visit(surface: &Surface, emit: &mut impl FnMut(Gauge)) {
    let size = (surface.image.w, surface.image.h);
    // A row crop keeps the full buffer in the shown image's mapping.
    let size = if surface.image.pixels.backing_len() > surface.image.pixels.len() {
        surface
            .scaling
            .other
            .as_ref()
            .map_or(size, |p| (p.width, p.height))
    } else {
        size
    };
    let owner = ("surface", surface.id);
    let name = if surface.dma.current.is_some() {
        "memory:Surface DMA-BUF fallback image"
    } else {
        "memory:Surface pixel copy"
    };
    emit(Gauge::new(
        name,
        "resident_page_estimate",
        owner,
        surface.image.pixels.resident_bytes(),
        size,
    ));
    emit(
        Gauge::new(
            "memory:Surface pixel span",
            "logical_size",
            owner,
            surface.image.pixels.backing_len(),
            size,
        )
        .detail(),
    );

    if let Some(parked) = &surface.scaling.other {
        let size = (parked.width, parked.height);
        emit(Gauge::new(
            "memory:Surface parked unscaled pixels",
            "resident_page_estimate",
            owner,
            parked.pixels.resident_bytes(),
            size,
        ));
        emit(
            Gauge::new(
                "memory:Surface parked unscaled span",
                "logical_size",
                owner,
                parked.pixels.len(),
                size,
            )
            .detail(),
        );
    }
    if let Some(copy) = surface
        .scaling
        .gpu_pixels
        .as_ref()
        .and_then(|cell| cell.get())
    {
        emit(Gauge::new(
            "memory:Surface CPU reader copy",
            "resident_page_estimate",
            owner,
            copy.resident_bytes(),
            size,
        ));
        emit(
            Gauge::new(
                "memory:Surface CPU reader span",
                "logical_size",
                owner,
                copy.len(),
                size,
            )
            .detail(),
        );
    }
    if let Some(hdr) = surface.image.hdr.as_ref() {
        emit(Gauge::new(
            "memory:Surface HDR native image",
            "resident_page_estimate",
            owner,
            hdr.raw_resident_bytes(),
            size,
        ));
    }
    borrowed_buffers(surface, emit);
}

fn borrowed_buffers(surface: &Surface, emit: &mut impl FnMut(Gauge)) {
    let size = (surface.image.w, surface.image.h);
    let owner = ("surface", surface.id);
    let spare = surface.dma.spare_bytes();
    if spare != 0 {
        emit(Gauge::new(
            "memory:DMA-BUF readback spare",
            "capacity",
            owner,
            spare,
            size,
        ));
    }
    let dma = surface
        .dma
        .current
        .as_ref()
        .and_then(|buffer| buffer.data::<crate::handlers::linux_dmabuf::Image>());
    if let Some(image) = dma
        && let Some(mapping) = image.map.as_ref()
    {
        emit(Gauge::new(
            "memory:Surface mapped DMA-BUF",
            "mapped_span",
            owner,
            mapping.mapped_bytes(),
            (image.width, image.height),
        ));
    }
    let shm = surface
        .held
        .as_ref()
        .and_then(|held| held.buffer().data::<crate::handlers::Buffer>());
    if let Some(buffer) = shm {
        emit(Gauge::new(
            "memory:Surface held SHM buffer",
            "logical_size",
            owner,
            buffer.stride * buffer.h as usize,
            (buffer.w, buffer.h),
        ));
    }
}
