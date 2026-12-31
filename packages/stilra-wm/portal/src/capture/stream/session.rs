//! One stream: its start request, the wm session's offer and pool, and
//! the PipeWire node. wm events are in `wm_events`, graph work in
//! `graph`.
use super::{
    damage::Damage,
    pointer::Pointer,
    resolve::Resolved,
    slots::{Pacer, Slots},
};

use crate::{
    capture::streams::{StreamEvent, StreamRequest},
    capture::{Key, WmRequest, reason},
};

use std::{
    io,
    os::fd::{BorrowedFd, OwnedFd},
    path::PathBuf,
};
use stilra_pipewire::link::NodeLink;
use stilra_pipewire::node::{Event, VideoFormat};
use stilra_sys::event::Poll;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Waiting for wm's topology.
    Locating,
    /// Session created; waiting for wm's first negotiation `done`.
    Offering,
    /// Node connected; waiting for its global id.
    Binding,
    /// Start replied; frames flow while PipeWire runs.
    Live,
    /// Over; the producer reports and drops it. `started`: Start was
    /// replied, so the session closes instead of failing.
    Over { started: bool },
}

/// The graph buffers of the current negotiation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Buffers {
    /// None negotiated, or handed over and not yet confirmed.
    Cleared,
    /// PipeWire asked for buffers and has not got them. A wm pool that
    /// arrives in any other state is kept for the next request.
    Wanted,
    /// PortBuffers sent: frames may flow.
    Ready,
}

/// wm's latest negotiation sequence.
#[derive(Debug, Default)]
pub(super) struct Offer {
    pub stream: (u32, u32),
    pub max: (u32, u32),
    /// MemFd fourccs in preference order.
    pub fourccs: Vec<u32>,
    /// DmaBuf (fourcc, modifier) pairs; wm sends them only to `share-dmabuf` apps.
    pub modifiers: Vec<(u32, u64)>,
    pub keepalive_ms: u32,
    pub serial: Option<u32>,
}

/// Video constraints last announced to PipeWire.
#[derive(Default, PartialEq, Eq)]
pub(super) struct VideoOffer {
    pub stream: (u32, u32),
    pub max: (u32, u32),
    pub formats: Vec<VideoFormat>,
    pub modifiers: Vec<u64>,
}

/// One wm pool slot's memfd.
#[derive(Debug)]
pub(super) struct SlotFd {
    pub fd: OwnedFd,
    pub offset: u32,
    pub stride: u32,
    pub size: u32,
}

/// The current wm pool.
#[derive(Debug, Default)]
pub(super) struct Pool {
    pub slots: Vec<Option<SlotFd>>,
    /// Plane 0 dma-buf of each slot (udmabuf over the slot memfd), for
    /// DmaBuf pools.
    pub dmabufs: Vec<Option<OwnedFd>>,
    /// Modifier of the dma-bufs; `None` for a MemFd-only pool.
    pub modifier: Option<u64>,
    pub fourcc: u32,
    pub size: (u32, u32),
    /// `done` arrived: every slot is known.
    pub complete: bool,
    /// Asked for; `done` not yet received.
    pub request: Option<PoolRequest>,
}

/// A `buffer_pool` request.
#[derive(Clone, Copy, Debug)]
pub(super) struct PoolRequest {
    /// `done` serial of the negotiation it answers.
    pub serial: u32,
    pub slots: u32,
    pub fourcc: u32,
    /// DmaBuf modifier; `None` asks for a MemFd-only pool.
    pub modifier: Option<u64>,
}

pub(super) struct Stream {
    pub key: Key,
    pub request: StreamRequest,
    pub phase: Phase,
    pub resolved: Option<Resolved>,
    pub offer: Offer,
    pub advertised: VideoOffer,
    pub pool: Pool,
    pub node: Option<NodeLink>,
    pub socket_path: Option<PathBuf>,
    /// Config `max-fps` at start; 0 = none.
    pub max_fps: u32,
    /// `WM_TEST_TIME_SCALE` divisor of the keepalive interval.
    pub time_scale: u64,
    pub slots: Slots,
    pub pacer: Pacer,
    pub damage: Damage,
    /// Metadata cursor: sprite, position and cursor-only buffers.
    pub pointer: Pointer,
    /// PipeWire Start received and not paused or suspended since.
    pub running: bool,
    pub buffers: Buffers,
    /// A driver cycle was triggered and has not completed.
    pub cycle_in_flight: bool,
    /// Start reply waiting for the producer to collect.
    pub pending_start: Option<StreamEvent>,
    /// Consumer maxFramerate, whole fps, once negotiated.
    pub consumer_fps: Option<u32>,
    /// Last frame published, for keepalive.
    pub last_publish_ns: u64,
    /// Slot of the last frame published; the keepalive resends it.
    pub last_published: Option<u32>,
    /// Compose time of the newest frame queued or published since the
    /// graph buffers or the refresh; a fill with the same pts repeats it.
    pub last_pts: Option<u64>,
    /// Identity of a traced video frame waiting for PipeWire publication.
    pub profile_frame: Option<(u32, u32, u64)>,
    /// When a refused publish or an empty cycle that lets the consumer
    /// hand a buffer back is tried again.
    pub retry_at: Option<u64>,
    /// Epoll registration of the node's fds.
    pub watching: Watching,
    /// Scratch for node events, empty between socket reads.
    pub node_events: Vec<Event>,
    /// The node removed by [`end`](Self::end), for the producer to
    /// collect.
    pub retired: Option<Retired>,
    /// Why the stream failed, for a desktop notification at the end.
    pub notice: Option<String>,
}

/// A removed node whose fds still have to leave the epoll set. The
/// daemon holds the same Transport eventfd, so closing it alone would
/// leave it registered.
pub(super) struct Retired {
    node: NodeLink,
    watching: Watching,
}

impl Retired {
    /// Removes the fds from `poll`; they close when `self` drops.
    pub fn unwatch(self, poll: &Poll) {
        if self.watching.socket {
            unwatch(poll, self.node.socket());
        }

        if self.watching.cycle
            && let Some(cycle_fd) = self.node.cycle_fd()
        {
            unwatch(poll, cycle_fd);
        }
    }
}

fn unwatch(poll: &Poll, fd: BorrowedFd<'_>) {
    if let Err(error) = poll.unwatch(fd) {
        stilra_log::warn!("app", "wm-portal: PipeWire fd left in the loop: {error}");
    }
}

#[derive(Debug, Default)]
pub(super) struct Watching {
    pub socket: bool,
    pub writing: bool,
    pub cycle: bool,
}

impl Stream {
    pub fn new(
        request: StreamRequest,
        max_fps: u32,
        time_scale: u64,
        socket_path: Option<PathBuf>,
    ) -> Self {
        Self {
            key: request.ticket,
            request,
            phase: Phase::Locating,
            resolved: None,
            offer: Offer::default(),
            advertised: Default::default(),
            pool: Pool::default(),
            node: None,
            socket_path,
            max_fps,
            time_scale,
            slots: Slots::new(0),
            pacer: Pacer::new(1, 1),
            damage: Damage::default(),
            pointer: Pointer::default(),
            running: false,
            buffers: Buffers::Cleared,
            cycle_in_flight: false,
            pending_start: None,
            consumer_fps: None,
            last_publish_ns: 0,
            last_published: None,
            last_pts: None,
            profile_frame: None,
            retry_at: None,
            watching: Watching::default(),
            node_events: Vec::new(),
            retired: None,
            notice: None,
        }
    }

    pub fn is_over(&self) -> bool {
        matches!(self.phase, Phase::Over { .. })
    }

    /// Ends the stream: wm session stopped with `stop_reason` (None when
    /// wm already stopped it), node removed.
    pub fn end(&mut self, stop_reason: Option<u32>, requests: &mut Vec<WmRequest>) {
        if self.is_over() {
            return;
        }

        if let Some(reason) = stop_reason
            && self.phase != Phase::Locating
        {
            requests.push(WmRequest::Stop {
                key: self.key,
                reason,
            });
        }

        if let Some(mut node) = self.node.take() {
            node.destroy();
            self.retired = Some(Retired {
                node,
                watching: std::mem::take(&mut self.watching),
            });
        }

        self.phase = Phase::Over {
            started: self.phase == Phase::Live,
        };
    }

    /// The frontend stopped the session: no event follows.
    pub fn abandon(&mut self, requests: &mut Vec<WmRequest>) {
        self.end(Some(reason::CLIENT), requests);
    }

    /// Reports the end to the ScreenCast session.
    pub fn finish(&mut self, events: &mut Vec<StreamEvent>, requests: &mut Vec<WmRequest>) {
        self.end(Some(reason::ERROR), requests);

        let ticket = self.key;

        let started = self.phase == Phase::Over { started: true };

        if let Some(body) = self.notice.take() {
            events.push(StreamEvent::Notice { ticket, body });
        }

        events.push(match started {
            true => StreamEvent::Ended { ticket },
            false => StreamEvent::Failed { ticket },
        });
    }

    /// Registers the node's fds once they exist; write interest follows
    /// the socket's backlog.
    pub fn watch(&mut self, poll: &Poll, socket_token: u64, cycle_token: u64) -> io::Result<()> {
        let Some(node) = &self.node else {
            return Ok(());
        };

        let writing = node.wants_write();

        if !self.watching.socket || self.watching.writing != writing {
            poll.watch_service(node.socket(), socket_token, true, writing, false)?;
            self.watching.socket = true;
            self.watching.writing = writing;
        }

        if !self.watching.cycle
            && let Some(cycle_fd) = node.cycle_fd()
        {
            poll.watch(cycle_fd, cycle_token)?;
            self.watching.cycle = true;
        }

        Ok(())
    }
}
