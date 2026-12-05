//! Scripted daemon steps, in the order libpipewire 1.6.11's
//! `client-node.c` sends them to a new video-source node. The automatic
//! script runs them as the portal answers; flows may call any step.
use super::{
    BUFFER_MEM, CONSUMER_ID, CONSUMER_OFFSET, EXTRA_IO_OFFSET, GRAPH_MEM, IO_OFFSET, METAS, MIX_ID,
    OWN_MEM, POSITION_OFFSET, SKELETON_SIZE,
    connection::{Stage, Stream},
    messages::{self, Skeleton},
    records::ClientRecord,
};

use stilra_pipewire::{
    abi::activation,
    node::{NODE_ID, VideoFormat},
    pod::{Rectangle, ids::node_command},
    protocol::{ID_INVALID, flags::use_buffers::ALLOC},
    shm::SharedWords,
};

use std::{net::Shutdown, os::fd::AsFd};
use stilra_sys::time::monotonic_ns;

impl Stream {
    /// Runs the next automatic step once the portal answered the last.
    pub(super) fn advance_script(&mut self) {
        if !self.options.auto || self.closed {
            return;
        }

        match self.stage {
            Stage::Connected if self.node_created() && self.announced().is_some() => {
                self.setup();
            }
            Stage::FormatSent { since } if self.received_since(since, carries_format) => {
                self.use_buffers(self.options.buffers);
            }
            Stage::BuffersSent { since } if self.received_since(since, is_port_buffers) => {
                self.start();
                self.stage = Stage::Started;
            }
            _ => {}
        }
    }

    /// Everything from Core Info to the Format: version gate, global,
    /// own activation and transport, graph block, consumer peer,
    /// position IO, consumer mix and its IO area.
    pub fn setup(&mut self) {
        let serial = [("object.serial", self.options.serial.as_str())];

        self.send(&messages::core_info(&self.options.version), &[]);
        self.send(
            &messages::bound_props(NODE_ID, self.options.global_id, &serial),
            &[],
        );
        self.send(&messages::add_mem(OWN_MEM), &[self.own.fd()]);
        self.send(
            &messages::transport(OWN_MEM, 0),
            &[self.node_wake.as_fd(), self.daemon_wake.as_fd()],
        );
        self.send(&messages::add_mem(GRAPH_MEM), &[self.graph.fd()]);
        self.send(
            &messages::set_activation(CONSUMER_ID, GRAPH_MEM, CONSUMER_OFFSET as u32),
            &[self.consumer_wake.as_fd()],
        );

        // A driver is its own target (`pw_node_peer_ref(this, this)`):
        // the consumer's trigger completes its cycle.
        if self.options.drives() {
            self.send(
                &messages::set_activation(self.options.global_id, OWN_MEM, 0),
                &[self.node_wake.as_fd()],
            );
        }

        self.send(
            &messages::set_position_io(GRAPH_MEM, POSITION_OFFSET as u32),
            &[],
        );
        self.send(&messages::mix_info(MIX_ID, CONSUMER_ID), &[]);
        self.send(
            &messages::port_set_io(MIX_ID, GRAPH_MEM, IO_OFFSET as u32),
            &[],
        );

        let size = self
            .options
            .format_size
            .or_else(|| self.announced().and_then(|params| params.max_size()))
            .expect("portal announced an EnumFormat size");

        self.send_format(size);
    }

    /// PortSetParam with a fixed BGRx format of `size`.
    pub fn send_format(&mut self, size: Rectangle) {
        self.send(&messages::port_format(Some((VideoFormat::Bgrx, size))), &[]);
        self.stage = Stage::FormatSent {
            since: self.records.len(),
        };
    }

    /// PortSetParam(Format) with no format: the stream is unnegotiated.
    pub fn clear_format(&mut self) {
        self.send(&messages::port_format(None), &[]);
    }

    /// PortUseBuffers with the alloc flag; the buffer block goes along
    /// the first time.
    pub fn use_buffers(&mut self, count: u32) {
        if !self.buffer_mem_sent {
            self.send(&messages::add_mem(BUFFER_MEM), &[self.buffers.fd()]);
            self.buffer_mem_sent = true;
        }

        let skeleton = Skeleton {
            mem_id: BUFFER_MEM,
            size: SKELETON_SIZE as u32,
            metas: &METAS,
        };

        self.send(&messages::use_buffers(count, ALLOC, &skeleton), &[]);
        self.stage = Stage::BuffersSent {
            since: self.records.len(),
        };
    }

    pub fn start(&mut self) {
        self.send(&messages::command(node_command::START), &[]);
    }

    pub fn pause(&mut self) {
        self.send(&messages::command(node_command::PAUSE), &[]);
    }

    pub fn suspend(&mut self) {
        self.send(&messages::command(node_command::SUSPEND), &[]);
    }

    /// Links a second consumer through `mix_id`; it never gets frames.
    pub fn add_extra_mix(&mut self, mix_id: u32, peer_id: u32) {
        self.send(&messages::mix_info(mix_id, peer_id), &[]);
        self.send(
            &messages::port_set_io(mix_id, GRAPH_MEM, EXTRA_IO_OFFSET as u32),
            &[],
        );
    }

    /// Unlinks the consumer of `mix_id`.
    pub fn remove_mix(&mut self, mix_id: u32) {
        self.send(&messages::mix_info(mix_id, ID_INVALID), &[]);
    }

    /// Removes peer `node_id` from the node's targets.
    pub fn remove_peer(&mut self, node_id: u32) {
        self.send(&messages::remove_activation(node_id), &[]);
    }

    /// Closes the connection as a daemon exit does; the portal sees EOF,
    /// then this side does.
    pub fn disconnect(&mut self) {
        // Already closed by the portal: nothing to shut down.
        let _ = self.socket.shutdown(Shutdown::Both);
    }

    /// One cycle of the foreign driver ([`super::FOLLOWER_CLOCK_ID`]):
    /// resets the portal's node and the consumer for this cycle, then
    /// triggers the portal's node and wakes it.
    pub fn drive_cycle(&mut self) {
        assert!(!self.options.drives(), "the portal's node drives");

        let now = monotonic_ns();
        let mut graph = self.graph.words();
        let mut own = self.own.words();

        for (words, base) in [(&mut graph, CONSUMER_OFFSET), (&mut own, 0)] {
            words
                .store_u32(base + activation::STATUS, activation::STATUS_NOT_TRIGGERED)
                .unwrap();
            words
                .store_i32(base + activation::STATE0_PENDING, 1)
                .unwrap();
        }

        if own.activation(0).trigger(now).unwrap() {
            self.node_wake.signal(1).unwrap();
        }
    }
}

fn carries_format(record: &ClientRecord) -> bool {
    matches!(record, ClientRecord::PortUpdate { params, .. } if params.has_format())
}

fn is_port_buffers(record: &ClientRecord) -> bool {
    matches!(record, ClientRecord::PortBuffers { .. })
}
