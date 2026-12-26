//! Pool, arm and wait commands, and the slot pixel readback.
use std::{collections::BTreeMap, os::fd::AsFd};

use stilra_sys::shared_mapping::SharedMapping;

use super::super::{Allocation, Delivery, Frame, Outcome, Pool, PoolTag, Rect, Slot};
use super::Driver;

mod delivery;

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

        stream.pools_made = stream
            .pools_made
            .checked_add(1)
            .ok_or("pool generation exhausted")?;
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
            damage: Vec::new(),
        };

        stream.pending_pool = Some(pool);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while self
            .stream(name)?
            .pending_pool
            .as_ref()
            .is_some_and(|p| matches!(p.allocation, Allocation::Pending))
        {
            if !self.dispatch_before(deadline)? {
                return Err(format!("timeout allocating pool for {name}").into());
            }
        }

        let stream = self.state.streams.get_mut(*name).ok_or("missing session")?;
        let pool = stream.pending_pool.take().ok_or("missing requested pool")?;
        let Allocation::Ready(size, selected) = pool.allocation else {
            pool.object.destroy();
            return Ok(format!("alloc_failed {name}"));
        };

        if let Some(previous) = stream.pool.replace(pool) {
            previous.object.destroy();
        }

        let pool = self.current_pool(name)?;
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

    fn current_pool(&self, name: &str) -> Outcome<&Pool> {
        self.stream(name)?
            .pool
            .as_ref()
            .ok_or_else(|| format!("session {name} has no pool").into())
    }

    /// The crop area of a slot as RGB rows, top to bottom.
    fn read_rgb(&mut self, name: &str, slot: u32, crop: Rect) -> Outcome<Vec<u8>> {
        let pool = self
            .state
            .streams
            .get_mut(name)
            .and_then(|stream| stream.pool.as_mut())
            .ok_or_else(|| format!("session {name} has no pool"))?;
        let Allocation::Ready(size, format) = pool.allocation else {
            return Err("pool not allocated".into());
        };

        let pq = format == XR30;
        let slot = pool
            .slots
            .get_mut(&slot)
            .ok_or_else(|| format!("session {name} has no slot {slot}"))?;

        let offset = slot.offset as usize;
        let stride = slot.stride as usize;
        validate_crop(crop, size, offset, stride, slot.size as usize)?;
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

fn validate_crop(
    crop: Rect,
    size: super::super::Size,
    offset: usize,
    stride: usize,
    length: usize,
) -> Outcome<()> {
    let end_x = crop
        .x
        .checked_add(crop.width)
        .ok_or("crop width overflow")?;
    let end_y = crop
        .y
        .checked_add(crop.height)
        .ok_or("crop height overflow")?;
    if crop.width == 0
        || crop.height == 0
        || end_x > size.width
        || end_y > size.height
        || end_x as usize * PIXEL_BYTES > stride
        || offset as u64 + u64::from(end_y - 1) * stride as u64 + u64::from(end_x) * 4
            > length as u64
    {
        return Err("crop outside slot".into());
    }
    Ok(())
}
