//! [`NodeLink`]: the connection, its control messages and the fds and
//! memory the daemon hands over.

use std::io;
use std::ops::Range;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;

use crate::node::{ClientNode, Config, Event, NegotiatedFormat, Outbox, Plane, VideoFormat};
use crate::pod::Rectangle;

use crate::{Error, Result};
use stilra_sys::eventfd::EventFd;

use super::incoming::{Fill, Receiver};
use super::memory::MemoryBlocks;
use super::outgoing::Sender;
use super::slot_fds::SlotFds;
use super::{SlotPlanes, codec_error};

/// The node's own activation eventfds from Transport.
pub(super) struct Transport {
    /// Own wake fd: written when this node is triggered (driving: the
    /// graph completed a cycle; following: the driver woke it).
    pub read: EventFd,
    /// Wakes the daemon's data loop for the node's server side. Held open
    /// for the node's lifetime; triggers go through the activation
    /// targets, so it is never written.
    pub _daemon_wake: EventFd,
}

/// Eventfd that triggers graph node `node_id` (from SetActivation).
pub(super) struct PeerSignal {
    pub node_id: u32,
    pub eventfd: EventFd,
}

/// One exported node on its own daemon connection; see the module docs.
///
/// Invariant: every block the node may reference is in `memory` before
/// the next daemon message is handled.
///
/// ```no_run
/// use stilra_pipewire::{link::{NodeLink, socket_path}, node::Config, pod::Rectangle};
///
/// # fn example() -> std::io::Result<()> {
/// let path = socket_path().ok_or(std::io::ErrorKind::NotFound)?;
/// let config = Config::video("recorder", Rectangle { width: 1920, height: 1080 }, 60);
/// let node = NodeLink::connect(&path, &config)?;
/// // Register node.socket() with the application's poll.
/// # Ok(())
/// # }
/// ```
pub struct NodeLink {
    pub(super) stream: UnixStream,
    pub(super) node: ClientNode,
    pub(super) outbox: Outbox,
    pub(super) sender: Sender,
    pub(super) receiver: Receiver,
    pub(super) memory: MemoryBlocks,
    pub(super) transport: Option<Transport>,
    pub(super) peers: Vec<PeerSignal>,
    pub(super) slot_fds: SlotFds,
    /// Global id from BoundProps; names the own node in cycle signals.
    pub(super) global_id: Option<u32>,
}

impl NodeLink {
    /// Connects to the daemon at `path` and sends the node handshake
    /// ([`ClientNode::connect`]).
    pub fn connect(path: &Path, config: &Config<'_>) -> io::Result<Self> {
        let stream = UnixStream::connect(path)?;

        stream.set_nonblocking(true)?;

        let mut outbox = Outbox::new();
        let node = ClientNode::connect(config, &mut outbox).map_err(codec_error)?;

        let mut link = Self {
            stream,
            node,
            outbox,
            sender: Sender::default(),
            receiver: Receiver::new(),
            memory: MemoryBlocks::default(),
            transport: None,
            peers: Vec::new(),
            slot_fds: SlotFds::default(),
            global_id: None,
        };

        link.flush()?;

        Ok(link)
    }

    /// Socket to watch: always readable interest, writable interest while
    /// [`wants_write`](Self::wants_write).
    pub fn socket(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    /// Unsent bytes wait for the socket to become writable.
    pub fn wants_write(&self) -> bool {
        self.sender.wants_write()
    }

    /// Sends queued messages; partial sends stay queued.
    pub fn flush(&mut self) -> io::Result<()> {
        self.sender
            .flush(self.stream.as_fd(), &mut self.outbox, &mut self.slot_fds)
    }

    pub fn negotiated_format(&self) -> Option<NegotiatedFormat> {
        self.node.negotiated_format()
    }

    /// The daemon's release, once its Core Info arrived; see
    /// [`ClientNode::daemon_version`](crate::node::ClientNode::daemon_version).
    pub fn daemon_version(&self) -> Option<u32> {
        self.node.daemon_version()
    }

    /// Buffers of the current DmaBuf modifier cannot be allocated: drop
    /// that modifier and re-announce the remaining formats (MemFd at least).
    pub fn modifier_failed(&mut self) -> Result<()> {
        self.node.modifier_failed(&mut self.outbox)?;

        self.flush()
            .map_err(|_| Error::State("PipeWire connection write failed"))
    }

    /// Updates the advertised format and buffer constraints of a live video node.
    pub fn set_video_offer(
        &mut self,
        stream_size: Rectangle,
        max_size: Rectangle,
        formats: &[VideoFormat],
        modifiers: &[u64],
    ) -> Result<()> {
        self.node
            .set_video_offer(stream_size, max_size, formats, modifiers, &mut self.outbox)?;

        self.flush()
            .map_err(|_| Error::State("PipeWire connection write failed"))
    }

    /// Reads until the socket drains and handles every complete message.
    /// Memory, Transport and peer events are applied here; every other
    /// event goes to `events`. A node failure arrives as
    /// [`Event::Failed`]; end of stream and io errors are errors.
    pub fn on_readable(&mut self, events: &mut Vec<Event>) -> io::Result<()> {
        loop {
            let fill = self.receiver.fill(self.stream.as_fd())?;

            self.dispatch_messages(events)?;

            if fill == Fill::Drained {
                break;
            }
        }

        self.flush()
    }

    /// Drains events raised by commands (for example
    /// [`Event::BuffersReady`] after [`provide_buffers`](Self::provide_buffers)).
    pub fn take_events(&mut self, events: &mut Vec<Event>) -> io::Result<()> {
        self.apply_events(&(0..0), events)
    }

    /// Answers [`Event::AllocateBuffers`] with the caller's slots. Slot
    /// fds are duplicated and kept until the next call, since the node
    /// offers the same slots again on later negotiations.
    pub fn provide_buffers(&mut self, slots: &[SlotPlanes<'_>]) -> Result<()> {
        let mut table = Vec::new();
        let mut slot_planes: Vec<Vec<Plane>> = Vec::with_capacity(slots.len());

        for slot in slots {
            let mut planes = Vec::with_capacity(slot.planes.len());

            for plane in slot.planes {
                let token = self
                    .slot_fds
                    .duplicate(plane.fd, &mut table)
                    .map_err(|_| Error::State("cannot duplicate slot fd"))?;

                planes.push(Plane {
                    fd: token,
                    offset: plane.offset,
                    size: plane.size,
                });
            }

            slot_planes.push(planes);
        }

        let slot_views: Vec<&[Plane]> = slot_planes.iter().map(Vec::as_slice).collect();

        self.node.provide_buffers(&slot_views, &mut self.outbox)?;
        self.slot_fds.replace(table);

        self.flush()
            .map_err(|_| Error::State("PipeWire connection write failed"))
    }

    /// Removes the node (Core Destroy) and sends it best-effort; drop the
    /// link afterwards to close the connection. The wake fd stays open
    /// until then, so the caller can take it out of its epoll set first.
    pub fn destroy(&mut self) {
        if self.node.destroy(&mut self.outbox).is_ok() {
            // The connection closes right after; a failed send changes
            // nothing, the daemon frees the node on disconnect anyway.
            let _ = self.flush();
        }

        self.peers.clear();
    }

    fn dispatch_messages(&mut self, events: &mut Vec<Event>) -> io::Result<()> {
        while let Some((frame, message_fds)) = self.receiver.next_frame()? {
            // A failing message moves the node to its failed state, which
            // it reports as `Event::Failed` among the events below.
            let _ = self.node.handle(&frame, &mut self.memory, &mut self.outbox);

            self.apply_events(&message_fds, events)?;
        }

        self.receiver.compact();

        Ok(())
    }

    /// Drains node events; `message_fds` are the fds of the message just
    /// handled.
    fn apply_events(
        &mut self,
        message_fds: &Range<usize>,
        events: &mut Vec<Event>,
    ) -> io::Result<()> {
        while let Some(event) = self.node.next_event() {
            match event {
                Event::MapMemory {
                    mem_id,
                    mem_type,
                    fd_index,
                    flags,
                } => {
                    let fd = self.receiver.take_fd(message_fds, fd_index)?;

                    self.memory.map(mem_id, mem_type, flags, fd)?;
                }
                Event::UnmapMemory { mem_id } => self.memory.unmap(mem_id),
                Event::Transport {
                    read_fd_index,
                    write_fd_index,
                } => {
                    let read = self.receiver.take_fd(message_fds, read_fd_index)?;
                    let write = self.receiver.take_fd(message_fds, write_fd_index)?;

                    self.transport = Some(Transport {
                        read: EventFd::from_fd(read),
                        _daemon_wake: EventFd::from_fd(write),
                    });
                }
                Event::PeerAdded {
                    node_id,
                    signal_fd_index,
                } => {
                    let fd = self.receiver.take_fd(message_fds, signal_fd_index)?;

                    self.peers.retain(|peer| peer.node_id != node_id);
                    self.peers.push(PeerSignal {
                        node_id,
                        eventfd: EventFd::from_fd(fd),
                    });
                }
                Event::PeerRemoved { node_id } => {
                    self.peers.retain(|peer| peer.node_id != node_id);
                }
                Event::NodeBound { global_id, .. } => {
                    self.global_id = Some(global_id);
                    events.push(event);
                }
                other => events.push(other),
            }
        }

        Ok(())
    }
}
