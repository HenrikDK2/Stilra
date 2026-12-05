//! One accepted portal connection: socket I/O with fd passing, the
//! decoded record log and the memory and eventfds of its graph.
use super::{
    DaemonOptions,
    consumer::ReceivedFrame,
    memory::{self, Block},
    messages,
    records::{self, BufferPlane, ClientRecord, Params},
};

use stilra_pipewire::frame::{self, MAX_PAYLOAD_SIZE};

use std::{
    collections::VecDeque,
    io::ErrorKind,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use stilra_sys::{ancillary, eventfd::EventFd};

/// Bytes read per readiness.
const READ_CHUNK: usize = 64 * 1024;

/// Progress of the automatic negotiation script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Waiting for the node and its EnumFormat.
    Connected,
    /// Format sent; waiting for the PortUpdate after record `since`
    /// that carries it.
    FormatSent { since: usize },
    /// PortUseBuffers sent; waiting for PortBuffers after record `since`.
    BuffersSent { since: usize },
    /// Start sent.
    Started,
}

/// Daemon side of one portal connection.
pub struct Stream {
    pub(super) socket: UnixStream,
    pub options: DaemonOptions,
    /// Received bytes not yet decoded.
    input: Vec<u8>,
    /// Received fds not yet claimed by a decoded message.
    fds: VecDeque<OwnedFd>,
    /// Every client message, oldest first.
    pub records: Vec<ClientRecord>,
    pub stage: Stage,
    /// EOF seen; the socket is out of the epoll set.
    pub closed: bool,
    pub(super) own: Block,
    pub(super) graph: Block,
    pub(super) buffers: Block,
    /// AddMem of [`Self::buffers`] went out.
    pub(super) buffer_mem_sent: bool,
    /// Transport read fd: the portal waits on it, the daemon signals it.
    pub(super) node_wake: EventFd,
    /// Transport write fd: the portal wakes the daemon with it.
    pub(super) daemon_wake: EventFd,
    /// The consumer's eventfd from SetActivation; the portal signals it.
    pub(super) consumer_wake: EventFd,
    /// Frames the consumer took, oldest first.
    pub frames: VecDeque<ReceivedFrame>,
    /// Buffer the consumer holds until [`Self::release`].
    pub(super) held: Option<u32>,
    /// Consumer wakeups without a new buffer.
    pub empty_cycles: u32,
    /// [`super::ConsumerMode::Hold`]: buffers the consumer keeps, oldest
    /// first, and those given back and not yet handed to the portal.
    pub(super) kept: VecDeque<u32>,
    pub(super) given_back: VecDeque<u32>,
}

impl Stream {
    pub(super) fn new(socket: UnixStream, options: DaemonOptions) -> Self {
        let eventfd = || EventFd::new(0, false).unwrap();

        Self {
            socket,
            own: memory::own_block(&options),
            graph: memory::graph_block(&options),
            buffers: memory::buffer_block(),
            options,
            input: Vec::new(),
            fds: VecDeque::new(),
            records: Vec::new(),
            stage: Stage::Connected,
            closed: false,
            buffer_mem_sent: false,
            node_wake: eventfd(),
            daemon_wake: eventfd(),
            consumer_wake: eventfd(),
            frames: VecDeque::new(),
            held: None,
            empty_cycles: 0,
            kept: VecDeque::new(),
            given_back: VecDeque::new(),
        }
    }

    pub(super) fn socket_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }

    pub(super) fn consumer_fd(&self) -> BorrowedFd<'_> {
        self.consumer_wake.as_fd()
    }

    /// Writes one message with its fds. A portal that already closed the
    /// connection is ignored; EOF on the read side reports it.
    pub(super) fn send(&self, bytes: &[u8], fds: &[BorrowedFd<'_>]) {
        let mut sent = 0;
        let mut attached = fds;

        while sent < bytes.len() {
            match ancillary::send(&self.socket, &bytes[sent..], attached) {
                Ok(count) => {
                    sent += count;
                    attached = &[];
                }
                Err(error) if is_disconnect(error.kind()) => return,
                Err(error) => panic!("pipewire send: {error}"),
            }
        }
    }

    /// Reads once, decodes complete messages and advances the script.
    pub(super) fn read_ready(&mut self) {
        let mut chunk = vec![0; READ_CHUNK];
        let mut fds = Vec::with_capacity(ancillary::MAX_FDS);

        let bytes = match ancillary::recv(&self.socket, &mut chunk, &mut fds) {
            Ok(received) => received.bytes,
            Err(error) if is_disconnect(error.kind()) => 0,
            Err(error) => panic!("pipewire recv: {error}"),
        };

        self.fds.extend(fds);

        if bytes == 0 {
            self.closed = true;
            return;
        }

        self.input.extend_from_slice(&chunk[..bytes]);

        while let Some(frame) = frame::decode(&self.input, MAX_PAYLOAD_SIZE).unwrap() {
            let header = frame.header;
            let payload = frame.payload.to_vec();
            let consumed = frame.consumed;
            let claimed: Vec<OwnedFd> = self.fds.drain(..header.n_fds as usize).collect();

            self.input.drain(..consumed);
            self.on_record(records::decode(&header, &payload, claimed));
        }

        self.advance_script();
    }

    fn on_record(&mut self, record: ClientRecord) {
        if let ClientRecord::Sync { id, seq } = record {
            self.send(&messages::done(id, seq), &[]);
        }

        self.records.push(record);
    }

    /// CreateObject arrived.
    pub fn node_created(&self) -> bool {
        self.records
            .iter()
            .any(|record| matches!(record, ClientRecord::CreateObject { .. }))
    }

    /// Params of the newest PortUpdate announcing EnumFormat.
    pub fn announced(&self) -> Option<&Params> {
        self.records.iter().rev().find_map(|record| match record {
            ClientRecord::PortUpdate { params, .. } if params.has_enum_format() => Some(params),
            _ => None,
        })
    }

    /// Every SetActive value, oldest first.
    pub fn set_active_values(&self) -> Vec<bool> {
        self.records
            .iter()
            .filter_map(|record| match record {
                ClientRecord::SetActive { active } => Some(*active),
                _ => None,
            })
            .collect()
    }

    /// Planes of the newest PortBuffers, per buffer id.
    pub fn port_buffers(&self) -> Option<&[Vec<BufferPlane>]> {
        self.records.iter().rev().find_map(|record| match record {
            ClientRecord::PortBuffers { buffers, .. } => Some(buffers.as_slice()),
            _ => None,
        })
    }

    /// PortBuffers messages received so far.
    pub fn port_buffers_count(&self) -> usize {
        self.records
            .iter()
            .filter(|record| matches!(record, ClientRecord::PortBuffers { .. }))
            .count()
    }

    /// Records after index `since` match `matches`.
    pub(super) fn received_since(&self, since: usize, matches: fn(&ClientRecord) -> bool) -> bool {
        self.records[since..].iter().any(matches)
    }
}

fn is_disconnect(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::BrokenPipe | ErrorKind::ConnectionReset)
}
