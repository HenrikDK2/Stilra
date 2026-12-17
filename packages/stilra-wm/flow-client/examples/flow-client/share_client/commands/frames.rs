//! Pool, arm and wait commands, and the slot pixel readback.
use std::{collections::BTreeMap, os::fd::AsFd};

use stilra_sys::shared_mapping::SharedMapping;

use super::super::{Allocation, Delivery, Frame, Outcome, Pool, PoolTag, Rect, Slot};
use super::Driver;

const XR24: u32 = u32::from_le_bytes(*b"XR24");
const XR30: u32 = u32::from_le_bytes(*b"XR30");

/// `wm_share_v1.memory.memfd`.
const MEMORY_MEMFD: u32 = 1;

/// `wm_share_v1.memory.dmabuf`.
const MEMORY_DMABUF: u32 = 2;

/// DRM_FORMAT_MOD_LINEAR, the modifier asked for with dmabuf memory.
const LINEAR: u64 = 0;

/// Bytes per XRGB8888 pixel.
const PIXEL_BYTES: usize = 4;

impl Driver {
    /// `pool NAME SLOTS [SERIAL [W H [MEMORY]]]`.
    pub(super) fn pool(&mut self, arguments: &[&str]) -> Outcome<String> {
        let [name, slots, options @ ..] = arguments else {
            return Ok("error pool".to_owned());
        };

        let slots: u32 = slots.parse()?;
        let handle = self.queue.handle();

        let stream = self
            .state
            .streams
            .get_mut(*name)
            .ok_or_else(|| format!("unknown session {name}"))?;

        let serial = match options.first() {
            Some(word) => word.parse()?,
            None => stream.serial,
        };

        let (max_width, max_height) = match options {
            [_, width, height, ..] => (width.parse()?, height.parse()?),
            _ => (stream.agreed.max.width, stream.agreed.max.height),
        };

        let memory = match options.get(3) {
            Some(word) => word.parse()?,
            None => MEMORY_MEMFD,
        };

        let fourcc = match options.get(4) {
            Some(&"XR30") => XR30,
            None => XR24,
            Some(other) => return Err(format!("unknown format {other}").into()),
        };

        let modifiers = if memory & MEMORY_DMABUF != 0 {
            LINEAR.to_ne_bytes().to_vec()
        } else {
            Vec::new()
        };

        stream.pools_made += 1;
        let generation = stream.pools_made;

        let tag = PoolTag {
            session: (*name).to_owned(),
            generation,
        };

        let object = stream.session.buffer_pool(
            serial, slots, fourcc, modifiers, memory, max_width, max_height, &handle, tag,
        );

        let pool = Pool {
            object,
            generation,
            slots: BTreeMap::new(),
            dmabufs: BTreeMap::new(),
            allocation: Allocation::Pending,
        };

        // Only the latest pool is kept. The replaced one is destroyed once the new
        // pool answered, so its stale capture failures still arrive.
        let replaced = stream.pool.replace(pool);

        while matches!(self.current_pool(name)?.allocation, Allocation::Pending) {
            self.queue.blocking_dispatch(&mut self.state)?;
        }

        if let Some(replaced) = replaced {
            replaced.object.destroy();
        }

        let pool = self.current_pool(name)?;

        let Allocation::Ready(size, selected) = pool.allocation else {
            return Ok(format!("alloc_failed {name}"));
        };

        assert_eq!(fourcc, selected);

        let (stride, bytes) = pool
            .slots
            .values()
            .next()
            .map_or((0, 0), |slot| (slot.stride, slot.size));

        // Every dma-buf must be a udmabuf over the slot memfd.
        let mut exporters: Vec<String> = pool
            .dmabufs
            .values()
            .map(|fd| stilra_sys_dmabuf::dmabuf::exporter_name(fd.as_fd()).unwrap_or_default())
            .collect();
        exporters.dedup();

        let fds = pool.slots.len();
        let dmabufs = pool.dmabufs.len();
        let exporter = exporters.join(",");

        Ok(format!(
            "pool {name} {size} stride={stride} size={bytes} slots={slots} fds={fds} \
             dmabufs={dmabufs} exporter={exporter}"
        ))
    }

    pub(super) fn arm(&mut self, name: &str, slot: u32) -> Outcome<String> {
        self.current_pool(name)?.object.capture(slot);
        self.acknowledge()
    }

    /// Take the oldest `ready` or `capture_failed` of this session, blocking until one arrives.
    pub(super) fn wait(&mut self, name: &str, dump: bool) -> Outcome<String> {
        let delivery = loop {
            if let Some(delivery) = self.take_delivery(name) {
                break delivery;
            }

            self.queue.blocking_dispatch(&mut self.state)?;
        };

        let slot = delivery.slot;

        let frame = match delivery.frame {
            Ok(frame) => frame,
            Err(reason) => return Ok(format!("failed {name} slot={slot} reason={reason}")),
        };

        if dump {
            let rgb = self.read_rgb(name, slot, frame.crop)?;
            std::fs::write(self.directory.join(format!("{name}.rgb")), rgb)?;
        }

        Ok(ready_line(name, slot, &frame))
    }

    fn current_pool(&self, name: &str) -> Outcome<&Pool> {
        self.stream(name)?
            .pool
            .as_ref()
            .ok_or_else(|| format!("session {name} has no pool").into())
    }

    /// Remove the oldest delivery for `name` and its `poll` token.
    fn take_delivery(&mut self, name: &str) -> Option<Delivery> {
        let state = &mut self.state;

        let index = state
            .deliveries
            .iter()
            .position(|delivery| delivery.session == name)?;

        let delivery = state.deliveries.remove(index)?;

        let kind = if delivery.frame.is_ok() {
            "ready"
        } else {
            "failed"
        };
        let token = format!("{kind}:{name}:{}", delivery.slot);

        if let Some(listed) = state.events.iter().position(|event| *event == token) {
            state.events.remove(listed);
        }

        Some(delivery)
    }

    /// The crop area of a slot as RGB rows, top to bottom.
    fn read_rgb(&mut self, name: &str, slot: u32, crop: Rect) -> Outcome<Vec<u8>> {
        let pool = self
            .state
            .streams
            .get_mut(name)
            .and_then(|stream| stream.pool.as_mut())
            .ok_or_else(|| format!("session {name} has no pool"))?;
        let pq = matches!(pool.allocation, Allocation::Ready(_, XR30));
        let slot = pool
            .slots
            .get_mut(&slot)
            .ok_or_else(|| format!("session {name} has no slot {slot}"))?;

        let offset = slot.offset as usize;
        let stride = slot.stride as usize;
        let mapping = mapping(slot)?;
        let row_bytes = crop.width as usize * PIXEL_BYTES;
        let mut row = vec![0; row_bytes];
        let sample_bytes = if pq { 6 } else { 3 };
        let mut rgb = Vec::with_capacity(crop.width as usize * crop.height as usize * sample_bytes);

        for y in crop.y..crop.y + crop.height {
            let start = offset + y as usize * stride + crop.x as usize * PIXEL_BYTES;

            mapping.read(start, &mut row)?;

            for &pixel in row.as_chunks::<PIXEL_BYTES>().0 {
                if pq {
                    let word = u32::from_le_bytes(pixel);

                    for shift in [20, 10, 0] {
                        rgb.extend_from_slice(&(((word >> shift) & 1023) as u16).to_be_bytes());
                    }
                } else {
                    rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
                }
            }
        }

        Ok(rgb)
    }
}

/// Map a slot read-only on first use.
fn mapping(slot: &mut Slot) -> Outcome<&SharedMapping> {
    if slot.mapping.is_none() {
        slot.mapping = Some(SharedMapping::read_only(
            slot.fd.as_fd(),
            slot.size as usize,
        )?);
    }

    slot.mapping
        .as_ref()
        .ok_or_else(|| "slot not mapped".into())
}

fn ready_line(name: &str, slot: u32, frame: &Frame) -> String {
    let rects: Vec<String> = frame.rects.iter().map(Rect::to_string).collect();

    format!(
        "ready {name} slot={slot} crop={} seq={} rects={}",
        frame.crop,
        frame.seq,
        rects.join(";")
    )
}
