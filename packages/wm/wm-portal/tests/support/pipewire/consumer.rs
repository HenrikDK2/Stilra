//! The consumer node: woken through its eventfd, it takes the buffer the
//! portal published in `spa_io_buffers`, reads the metas, chunk and first
//! pixel, and on release finishes its activation and triggers the driver
//! like `trigger_targets` in libpipewire's `impl-node.c`.
use super::{
    CHUNK_OFFSET, CONSUMER_OFFSET, CROP_OFFSET, CURSOR_OFFSET, ConsumerMode, DAMAGE_OFFSET,
    DAMAGE_REGIONS, HEADER_OFFSET, IO_OFFSET, SKELETON_SIZE, connection::Stream,
};

use stilra_pipewire::{
    abi::{activation, chunk, data_type, io_buffers, meta, status},
    meta::{Chunk, HeaderMeta, Region},
    protocol::ID_INVALID,
    shm::{
        SharedWords,
        io_buffers::{self as io, IoBuffersState},
    },
};

use stilra_sys::{shared_mapping::SharedMapping, time::monotonic_ns};

/// Bytes of one BGRx pixel.
const PIXEL_SIZE: usize = 4;

/// One frame the consumer took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedFrame {
    pub buffer_id: u32,
    /// `spa_io_buffers.status` when taken (`HAVE_DATA`).
    pub io_status: u32,
    pub header: HeaderMeta,
    pub crop: Region,
    /// Valid regions before the end marker.
    pub damage: Vec<Region>,
    pub chunk: Chunk,
    pub cursor_position: (i32, i32),
    /// First BGRx word at the chunk offset; `None` for DmaBuf.
    pub first_pixel: Option<u32>,
    /// `signal_time` the portal wrote when it triggered the consumer.
    pub signal_time: u64,
}

impl Stream {
    /// The portal signalled the consumer's eventfd.
    pub(super) fn consumer_ready(&mut self) {
        if self.consumer_wake.read().unwrap().is_none() {
            return;
        }

        let now = monotonic_ns();
        let mut words = self.graph.words();

        if !words.activation(CONSUMER_OFFSET).wake(now).unwrap() {
            return;
        }

        let state = io::read(&words, IO_OFFSET).unwrap();

        if self.options.consumer == ConsumerMode::Hold {
            return self.process_holding(state, now);
        }

        if state.has_data() && self.held != Some(state.buffer_id) {
            let frame = self.read_frame(state.buffer_id, state.status);

            self.held = Some(state.buffer_id);
            self.frames.push_back(frame);

            // Synchronous: the held buffer completes the cycle on release.
            if self.options.consumer == ConsumerMode::Async {
                self.finish_cycle(now);
            }

            return;
        }

        if self.held.is_none() || self.options.consumer == ConsumerMode::Async {
            self.empty_cycles += 1;
            self.finish_cycle(now);
        }
    }

    /// [`ConsumerMode::Hold`]: keeps a new buffer, then hands back one
    /// given-back buffer when the io slot is free for it (`pw_stream`
    /// recycles only into `SPA_ID_INVALID` or after taking a buffer).
    fn process_holding(&mut self, state: IoBuffersState, now: u64) {
        if state.has_data() {
            let frame = self.read_frame(state.buffer_id, state.status);

            self.kept.push_back(state.buffer_id);
            self.frames.push_back(frame);
        } else {
            self.empty_cycles += 1;
        }

        let slot_free = state.has_data() || state.buffer_id == ID_INVALID;

        let handed_back = match slot_free {
            true => self.given_back.pop_front().unwrap_or(ID_INVALID),
            false => state.buffer_id,
        };

        let mut words = self.graph.words();

        words
            .store_u32(IO_OFFSET + io_buffers::BUFFER_ID, handed_back)
            .unwrap();
        words
            .store_u32(IO_OFFSET + io_buffers::STATUS, status::NEED_DATA)
            .unwrap();
        self.finish_cycle(now);
    }

    /// [`ConsumerMode::Hold`]: the app is done with its oldest buffer;
    /// the consumer hands it back in its next cycle.
    pub fn give_back(&mut self) {
        let buffer = self.kept.pop_front().expect("consumer keeps a buffer");

        self.given_back.push_back(buffer);
    }

    /// Hands the held buffer back (`NEED_DATA`), finishes the consumer's
    /// cycle and triggers the driver.
    pub fn release(&mut self) {
        self.held.take().expect("consumer holds a frame");

        let mut words = self.graph.words();

        words
            .store_u32(IO_OFFSET + io_buffers::STATUS, status::NEED_DATA)
            .unwrap();
        self.finish_cycle(monotonic_ns());
    }

    /// `AWAKE -> FINISHED`, then, when this node drives, the trigger of
    /// its own activation that completes the cycle. A foreign driver
    /// runs the next cycle through [`Stream::drive_cycle`].
    fn finish_cycle(&mut self, now: u64) {
        let mut graph = self.graph.words();
        let process_status = status::NEED_DATA as i32;
        let was_awake = graph
            .activation(CONSUMER_OFFSET)
            .finish(now, process_status)
            .unwrap();

        if !was_awake || !self.options.drives() {
            return;
        }

        let mut own = self.own.words();

        if own.activation(0).trigger(now).unwrap() {
            self.node_wake.signal(1).unwrap();
        }
    }

    fn read_frame(&self, buffer_id: u32, io_status: u32) -> ReceivedFrame {
        let metas = self.buffers.mapping();
        let base = buffer_id as usize * SKELETON_SIZE;
        let chunk = read_chunk(metas, base + CHUNK_OFFSET);
        let signal_time = self
            .graph
            .words()
            .load_u64(CONSUMER_OFFSET + activation::SIGNAL_TIME)
            .unwrap();

        ReceivedFrame {
            buffer_id,
            io_status,
            header: read_header(metas, base + HEADER_OFFSET),
            crop: read_region(metas, base + CROP_OFFSET),
            damage: read_damage(metas, base + DAMAGE_OFFSET),
            first_pixel: self.first_pixel(buffer_id, &chunk),
            chunk,
            cursor_position: (
                metas
                    .load_u32(base + CURSOR_OFFSET + meta::CURSOR_POSITION)
                    .unwrap() as i32,
                metas
                    .load_u32(base + CURSOR_OFFSET + meta::CURSOR_POSITION + 4)
                    .unwrap() as i32,
            ),
            signal_time,
        }
    }

    /// Maps the slot's memfd read-only and reads one pixel.
    fn first_pixel(&self, buffer_id: u32, chunk: &Chunk) -> Option<u32> {
        let buffers = self.port_buffers().expect("PortBuffers before frames");
        let plane = &buffers[buffer_id as usize][0];

        if plane.data_type != data_type::MEM_FD {
            return None;
        }

        let offset = plane.map_offset as usize + chunk.offset as usize;
        let mapping = SharedMapping::read_only(&plane.fd, offset + PIXEL_SIZE).unwrap();
        let mut pixel = [0; PIXEL_SIZE];

        mapping.read(offset, &mut pixel).unwrap();

        Some(u32::from_le_bytes(pixel))
    }
}

fn read_header(metas: &SharedMapping, offset: usize) -> HeaderMeta {
    HeaderMeta {
        flags: metas.load_u32(offset + meta::HEADER_FLAGS).unwrap(),
        offset: metas.load_u32(offset + meta::HEADER_OFFSET).unwrap(),
        pts: metas.load_u64(offset + meta::HEADER_PTS).unwrap() as i64,
        dts_offset: metas.load_u64(offset + meta::HEADER_DTS_OFFSET).unwrap() as i64,
        seq: metas.load_u64(offset + meta::HEADER_SEQ).unwrap(),
    }
}

fn read_region(metas: &SharedMapping, offset: usize) -> Region {
    Region {
        x: metas.load_u32(offset + meta::REGION_X).unwrap() as i32,
        y: metas.load_u32(offset + meta::REGION_Y).unwrap() as i32,
        width: metas.load_u32(offset + meta::REGION_WIDTH).unwrap(),
        height: metas.load_u32(offset + meta::REGION_HEIGHT).unwrap(),
    }
}

/// Regions up to the first zero-size end marker.
fn read_damage(metas: &SharedMapping, offset: usize) -> Vec<Region> {
    (0..DAMAGE_REGIONS)
        .map(|index| read_region(metas, offset + index * meta::REGION_SIZE))
        .take_while(Region::is_valid)
        .collect()
}

fn read_chunk(metas: &SharedMapping, offset: usize) -> Chunk {
    Chunk {
        offset: metas.load_u32(offset + chunk::OFFSET).unwrap(),
        size: metas.load_u32(offset + chunk::BYTES).unwrap(),
        stride: metas.load_u32(offset + chunk::STRIDE).unwrap() as i32,
        flags: metas.load_u32(offset + chunk::FLAGS).unwrap() as i32,
    }
}
