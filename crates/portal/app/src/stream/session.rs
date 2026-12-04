//! One stream: its start request, the wm session's offer and pool, and
//! the PipeWire node. wm events land here; graph work is in `graph`.
use super::{
    damage::Damage,
    frames::ReadyFrame,
    resolve::Resolved,
    slots::{Pacer, Slots},
};

use crate::{
    capture::{CaptureEvent, Key, WmRequest, reason},
    pipewire::NodeLink,
    streams::{StreamEvent, StreamRequest},
};

use shared_pipewire::{meta::Region, node::Event};
use std::{io, os::fd::OwnedFd, path::PathBuf};
use wm_sys::event::Poll;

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
    pub keepalive_ms: u32,
    pub serial: Option<u32>,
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
}

pub(super) struct Stream {
    pub key: Key,
    pub request: StreamRequest,
    pub phase: Phase,
    pub resolved: Option<Resolved>,
    pub offer: Offer,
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
            let _ = poll.unwatch(self.node.socket());
        }

        if self.watching.cycle
            && let Some(cycle_fd) = self.node.cycle_fd()
        {
            let _ = poll.unwatch(cycle_fd);
        }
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
            pool: Pool::default(),
            node: None,
            socket_path,
            max_fps,
            time_scale,
            slots: Slots::new(0),
            pacer: Pacer::new(1, 1),
            damage: Damage::default(),
            running: false,
            buffers: Buffers::Cleared,
            cycle_in_flight: false,
            pending_start: None,
            consumer_fps: None,
            last_publish_ns: 0,
            last_published: None,
            retry_at: None,
            watching: Watching::default(),
            node_events: Vec::new(),
            retired: None,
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

        events.push(match started {
            true => StreamEvent::Ended { ticket },
            false => StreamEvent::Failed { ticket },
        });
    }

    pub fn capture_event(
        &mut self,
        event: CaptureEvent,
        now_ns: u64,
        requests: &mut Vec<WmRequest>,
    ) {
        match event {
            CaptureEvent::Topology(topology) => self.located(&topology, requests),
            CaptureEvent::Constraints {
                stream_width,
                stream_height,
                max_width,
                max_height,
            } => {
                self.offer.stream = (stream_width, stream_height);
                self.offer.max = (max_width, max_height);
                self.offer.fourccs.clear();
            }
            CaptureEvent::Format { fourcc } => self.offer.fourccs.push(fourcc),
            CaptureEvent::Policy { keepalive_ms, .. } => self.offer.keepalive_ms = keepalive_ms,
            CaptureEvent::Done { serial } => {
                self.offer.serial = Some(serial);

                if self.phase == Phase::Offering {
                    self.connect(requests);
                }
            }
            CaptureEvent::Stopped { .. } => self.end(None, requests),
            CaptureEvent::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => self.slot_memfd(
                slot,
                SlotFd {
                    fd,
                    offset,
                    stride,
                    size,
                },
            ),
            CaptureEvent::PoolDone {
                fourcc,
                width,
                height,
                ..
            } => {
                self.pool.fourcc = fourcc;
                self.pool.size = (width, height);
                self.pool.complete = true;
                self.pool.request = None;
                self.offer_slots(requests);
            }
            CaptureEvent::AllocFailed => self.alloc_failed(requests),
            CaptureEvent::Damage {
                x,
                y,
                width,
                height,
            } => self.damage.add(Region {
                x: x as i32,
                y: y as i32,
                width,
                height,
            }),
            CaptureEvent::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                pts,
                seq,
            } => {
                let crop = Region {
                    x: crop_x as i32,
                    y: crop_y as i32,
                    width: crop_width,
                    height: crop_height,
                };

                let ready = ReadyFrame {
                    slot,
                    crop,
                    pts,
                    seq,
                };

                self.frame_ready(ready, now_ns, requests);
            }
            CaptureEvent::CaptureFailed { slot, .. } => {
                self.slots.capture_failed(slot);
                self.arm(now_ns, requests);
            }
            // Dmabuf (S13), card states (frames show them) and extra
            // viewer unlinking (no link control without a registry).
            CaptureEvent::SlotDmabuf { .. }
            | CaptureEvent::Modifier { .. }
            | CaptureEvent::State { .. }
            | CaptureEvent::StopViewer { .. } => {}
        }
    }

    /// Topology known: resolve the selection and create the wm session.
    fn located(&mut self, topology: &crate::capture::Topology, requests: &mut Vec<WmRequest>) {
        if self.phase != Phase::Locating {
            return;
        }

        let Some(resolved) =
            super::resolve::resolve(&self.request.selection, self.request.cursor_mode, topology)
        else {
            self.end(None, requests);
            return;
        };

        requests.push(WmRequest::CreateSession {
            key: self.key,
            source: resolved.source.clone(),
            switchable: resolved.switchable,
            cursor_mode: resolved.cursor_mode,
            size_mode: resolved.size_mode,
            stream_width: resolved.stream_size.0,
            stream_height: resolved.stream_size.1,
            app_id: self.request.app_id.clone(),
            label: self.request.app_id.clone(),
        });

        self.resolved = Some(resolved);
        self.phase = Phase::Offering;
        self.reset_pacer();
    }

    fn slot_memfd(&mut self, slot: u32, slot_fd: SlotFd) {
        let index = slot as usize;

        if index >= super::slots::MAX_SLOTS {
            return;
        }

        if self.pool.slots.len() <= index {
            self.pool.slots.resize_with(index + 1, || None);
        }

        self.pool.slots[index] = Some(slot_fd);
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
