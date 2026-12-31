//! PipeWire stream producer (slice S10): one wm capture session and one
//! client node per ScreenCast session.
//!
//! Start: query wm's topology, resolve the selection, create the wm
//! session, connect a client node sized to wm's constraints, reply once
//! the node is bound. Negotiation asks wm for a slot pool that matches
//! the PipeWire buffers; slots go to PipeWire unchanged. Frames: the
//! portal arms one slot at a time, paced to the rate cap; wm fills it,
//! the portal writes metas and publishes it in the next graph cycle.
//! Static content arms nothing new and wakes nothing.
mod cycles;
pub(crate) mod damage;
mod frames;
mod graph;
mod negotiate;
mod pointer;
pub mod resolve;
mod session;
pub mod slots;
mod wm_events;

use crate::streams::{StreamEvent, StreamRequest, Streams};
use wm_portal_core::capture::{CaptureEvent, Key, WmRequest};

use session::{Retired, Stream};
use std::{collections::HashMap, io};
use stilra_sys::event::{Poll, Timer};

/// First epoll token of the producer; tokens below belong to the portal.
pub const FIRST_TOKEN: u64 = 16;

/// The producer's pacing and keepalive timer.
const TIMER_TOKEN: u64 = FIRST_TOKEN;

/// Per stream: PipeWire socket and Transport eventfd.
const TOKENS_PER_STREAM: u64 = 2;
const SOCKET_OFFSET: u64 = 0;
const CYCLE_OFFSET: u64 = 1;

pub struct Producer {
    streams: HashMap<Key, Stream>,
    /// Nodes of ended streams; their fds leave the epoll set in the next
    /// [`watch`](Streams::watch).
    retired: Vec<Retired>,
    events: Vec<StreamEvent>,
    requests: Vec<WmRequest>,
    timer: Timer,
    /// Deadline the timer is set to, to skip redundant re-arms.
    timer_deadline: Option<u64>,
    /// The timer is in the portal's epoll set.
    timer_watched: bool,
    /// Config `max-fps`; 0: no cap beyond consumer and output.
    max_fps: u32,
    /// `WM_TEST_TIME_SCALE`, read once at startup.
    time_scale: u64,
}

impl Producer {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            streams: HashMap::new(),
            retired: Vec::new(),
            events: Vec::new(),
            requests: Vec::new(),
            timer: Timer::new()?,
            timer_deadline: None,
            timer_watched: false,
            max_fps: 0,
            time_scale: u64::from(stilra_os_api::time::scale()),
        })
    }

    fn socket_token(key: Key) -> u64 {
        FIRST_TOKEN + 1 + key * TOKENS_PER_STREAM + SOCKET_OFFSET
    }

    fn cycle_token(key: Key) -> u64 {
        FIRST_TOKEN + 1 + key * TOKENS_PER_STREAM + CYCLE_OFFSET
    }

    /// Stream key and fd offset of a producer token.
    fn split_token(token: u64) -> Option<(Key, u64)> {
        let index = token.checked_sub(FIRST_TOKEN + 1)?;

        Some((index / TOKENS_PER_STREAM, index % TOKENS_PER_STREAM))
    }

    /// Drops ended streams, reporting them, and re-arms the timer.
    fn settle(&mut self, now_ns: u64) {
        for stream in self.streams.values_mut() {
            self.events.extend(stream.pending_start.take());
        }

        let ended: Vec<Key> = self
            .streams
            .iter()
            .filter(|(_, stream)| stream.is_over())
            .map(|(key, _)| *key)
            .collect();

        for key in ended {
            if let Some(mut stream) = self.streams.remove(&key) {
                stream.finish(&mut self.events, &mut self.requests);
                self.retired.extend(stream.retired.take());
            }
        }

        let deadline = self
            .streams
            .values_mut()
            .filter_map(|stream| stream.deadline(now_ns))
            .min();

        self.rearm(deadline);
    }

    /// Sets the timer only when `deadline` is earlier than the armed one
    /// or nothing is armed, so a deadline that moves with every frame
    /// costs no syscall. An early fire finds nothing due and re-arms at
    /// the real deadline ([`ready`](Streams::ready) clears the armed one).
    fn rearm(&mut self, deadline: Option<u64>) {
        let target = match (deadline, self.timer_deadline) {
            // Zero disarms once no stream is left.
            (None, Some(_)) if self.streams.is_empty() => 0,
            (Some(new), Some(armed)) if new < armed => new,
            (Some(new), None) => new,
            _ => return,
        };

        // A deadline already past fires at once.
        match self.timer.set_at(target) {
            Ok(()) => self.timer_deadline = deadline,
            Err(error) => stilra_log::warn!("app", "wm-portal: stream timer not set: {error}"),
        }
    }
}

impl Streams for Producer {
    fn start(&mut self, request: StreamRequest) {
        let key = request.ticket;
        let stream = Stream::new(
            request,
            self.max_fps,
            self.time_scale,
            stilra_pipewire::link::socket_path(),
        );

        self.requests.push(WmRequest::QueryTopology { key });
        self.streams.insert(key, stream);
    }

    fn stop(&mut self, ticket: u64) {
        if let Some(mut stream) = self.streams.remove(&ticket) {
            stream.abandon(&mut self.requests);
            self.retired.extend(stream.retired.take());
        }
    }

    fn take_events(&mut self, events: &mut Vec<StreamEvent>) {
        events.append(&mut self.events);
    }

    fn set_max_fps(&mut self, max_fps: u32) {
        self.max_fps = max_fps;
    }

    fn capture_event(&mut self, key: Key, event: CaptureEvent) {
        let now_ns = stilra_sys::time::monotonic_ns();

        if let Some(stream) = self.streams.get_mut(&key) {
            stream.capture_event(event, now_ns, &mut self.requests);
        }

        self.settle(now_ns);
    }

    fn take_wm_requests(&mut self, requests: &mut Vec<WmRequest>) {
        requests.append(&mut self.requests);
    }

    fn watch(&mut self, poll: &Poll) -> io::Result<()> {
        if !self.timer_watched {
            self.timer.watch(poll, TIMER_TOKEN)?;
            self.timer_watched = true;
        }

        for retired in self.retired.drain(..) {
            retired.unwatch(poll);
        }

        for (key, stream) in &mut self.streams {
            stream.watch(poll, Self::socket_token(*key), Self::cycle_token(*key))?;
        }

        Ok(())
    }

    fn ready(&mut self, token: u64) {
        let now_ns = stilra_sys::time::monotonic_ns();

        if token == TIMER_TOKEN {
            if let Err(error) = self.timer.consume() {
                stilra_log::warn!("app", "wm-portal: stream timer not read: {error}");
            }
            self.timer_deadline = None;

            for stream in self.streams.values_mut() {
                stream.timer(now_ns, &mut self.requests);
            }
        } else if let Some((key, offset)) = Self::split_token(token)
            && let Some(stream) = self.streams.get_mut(&key)
        {
            match offset {
                SOCKET_OFFSET => stream.socket_ready(now_ns, &mut self.requests),
                _ => stream.cycle_ready(now_ns, &mut self.requests),
            }
        }

        self.settle(now_ns);
    }
}
