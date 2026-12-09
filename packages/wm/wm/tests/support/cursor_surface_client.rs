//! `proto-cursor-surface`: sets client cursor surfaces with `wl_pointer.set_cursor`.
//! After pointer focus it commits a 4x3 red sprite, then sets it with hotspot 1,2
//! (prints `cursor set`). Each line on stdin picks the next step and prints its name:
//! `grow` commits a 6x6 blue buffer on the same surface, `scale` commits an 8x8
//! green buffer with buffer scale 2, `big` a 300x300 shm buffer, `dma` a 32x32
//! ARGB dma-buf of one gray pixel (prints `cursor dma skipped` when
//! /dev/udmabuf is missing), `glass` a 16x16 buffer of white at half coverage, `hide`
//! sets a null surface.
use super::protocols_client::{Probe, map_window};
use super::*;
use std::io::BufRead;
use std::os::fd::AsFd;
use stilra_sys::dmabuf::Udmabuf;
use stilra_sys::memory::OutputMemory;
use wayland_client::Proxy;
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as dmabuf,
};

delegate_noop!(Probe: ignore dmabuf::ZwpLinuxDmabufV1);
delegate_noop!(Probe: ignore params::ZwpLinuxBufferParamsV1);

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

impl Dispatch<wl_buffer::WlBuffer, std::sync::atomic::AtomicBool> for Probe {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        released: &std::sync::atomic::AtomicBool,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        released.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

const RED: u32 = 0xffff_0000;
const BLUE: u32 = 0xff00_00ff;
const GREEN: u32 = 0xff00_ff00;
const GRAY: u32 = 0xff80_8080;
/// White at half coverage, premultiplied.
const GLASS: u32 = 0x8080_8080;

pub(super) fn run(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let pointer = seat.get_pointer(q, ());
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let _window = map_window(globals, queue, probe)?;
    eprintln!("cursor ready");

    let serial = loop {
        if let Some(serial) = probe.entered {
            break serial;
        }

        queue.blocking_dispatch(probe)?;
    };

    let cursor = compositor.create_surface(q, ());
    let mut keep = Vec::new();
    let mut held = Vec::new();
    let mut show = |size: (u32, u32),
                    pixel: u32,
                    scale: i32,
                    queue: &mut Queue,
                    probe: &mut Probe|
     -> Result<(), Error> {
        let format = wl_shm::Format::Argb8888;
        let (buffer, file) = harness::solid_buffer(globals, q, size.0, size.1, format, pixel)?;
        cursor.set_buffer_scale(scale);
        cursor.attach(Some(&buffer), 0, 0);
        cursor.damage_buffer(0, 0, size.0 as i32, size.1 as i32);
        cursor.commit();
        keep.push((buffer, file));

        queue.roundtrip(probe)?;

        Ok(())
    };

    // Commit first, then set: the pixels are known when the request arrives.
    show((4, 3), RED, 1, queue, probe)?;
    pointer.set_cursor(serial, Some(&cursor), 1, 2);
    queue.roundtrip(probe)?;
    eprintln!("cursor set");

    for step in std::io::stdin().lock().lines() {
        match step?.as_str() {
            "grow" => show((6, 6), BLUE, 1, queue, probe)?,
            "scale" => show((8, 8), GREEN, 2, queue, probe)?,
            "big" => show((300, 300), BLUE, 1, queue, probe)?,
            "glass" => show((16, 16), GLASS, 1, queue, probe)?,
            "dma" => match dma_buffer(globals, q)? {
                Some((buffer, memory)) => {
                    cursor.attach(Some(&buffer), 0, 0);
                    cursor.damage_buffer(0, 0, DMA_SIDE as i32, DMA_SIDE as i32);
                    cursor.commit();
                    // The compositor keeps the copied pixels, so the client can reuse
                    // this buffer without committing a replacement first.
                    let released = buffer.data::<std::sync::atomic::AtomicBool>().unwrap();

                    while !released.load(std::sync::atomic::Ordering::Relaxed) {
                        queue.blocking_dispatch(probe)?;
                    }

                    held.push((buffer, memory));
                }
                None => eprintln!("cursor dma skipped"),
            },
            "hide" => pointer.set_cursor(serial, None, 0, 0),
            other => return Err(format!("unknown step {other}").into()),
        }

        queue.roundtrip(probe)?;
        eprintln!("cursor step done");
    }

    Ok(())
}

const DMA_SIDE: u32 = 32;

/// A dma-buf cursor buffer and what keeps its memory alive.
type DmaCursor = (wl_buffer::WlBuffer, Box<dyn std::any::Any>);

/// A 32x32 ARGB8888 dma-buf of `GRAY` and what keeps it alive; `None` without /dev/udmabuf.
fn dma_buffer(
    globals: &wayland_client::globals::GlobalList,
    handle: &wayland_client::QueueHandle<Probe>,
) -> Result<Option<DmaCursor>, Error> {
    let Ok(udmabuf) = Udmabuf::open() else {
        return Ok(None);
    };

    // One page: udmabuf needs page-aligned sizes.
    let size = (DMA_SIDE * DMA_SIDE * 4) as usize;
    let (mut backing, memory) = OutputMemory::wayland_pool(size)?;
    backing.copy(0, &GRAY.to_le_bytes().repeat(size / 4))?;
    let fd = udmabuf.create(memory.as_fd(), 0, size as u64)?;

    let manager: dmabuf::ZwpLinuxDmabufV1 = globals.bind(handle, 4..=4, ())?;
    let params = manager.create_params(handle, ());
    params.add(fd.as_fd(), 0, 0, DMA_SIDE * 4, 0, 0);

    let buffer = params.create_immed(
        DMA_SIDE as i32,
        DMA_SIDE as i32,
        u32::from_le_bytes(*b"AR24"),
        params::Flags::empty(),
        handle,
        std::sync::atomic::AtomicBool::new(false),
    );

    Ok(Some((buffer, Box::new((backing, memory, fd)))))
}
