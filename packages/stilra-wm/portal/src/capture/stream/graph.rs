//! The PipeWire node's events: global id for the Start reply, format,
//! buffers, stream state, extra viewers and failure.
use super::session::{Buffers, Phase, Stream};

use crate::{
    capture::streams::{StreamEvent, StreamInfo},
    capture::{WmRequest, memory, reason},
};

use stilra_pipewire::{
    Error,
    abi::{self, format_version},
    link::NodeLink,
    node::Event,
};

impl Stream {
    pub fn socket_ready(&mut self, now_ns: u64, requests: &mut Vec<WmRequest>) {
        let Some(node) = &mut self.node else {
            return;
        };

        let mut events = std::mem::take(&mut self.node_events);
        let result = node.on_readable(&mut events);

        for event in events.drain(..) {
            self.node_event(event, now_ns, requests);
        }

        self.node_events = events;

        if let Err(error) = result {
            stilra_log::warn!("app", "wm-portal: PipeWire connection lost: {error}");
            self.end(Some(reason::ERROR), requests);
        }
    }

    pub(super) fn node_event(&mut self, event: Event, now_ns: u64, requests: &mut Vec<WmRequest>) {
        match event {
            Event::NodeBound { global_id, serial } => self.bound(global_id, serial),
            Event::FormatNegotiated(format) => {
                let rate = format.max_framerate;

                self.consumer_fps =
                    (rate.num > 0 && rate.denom > 0).then(|| rate.num.div_ceil(rate.denom));
                self.reset_pacer();

                let memory = match format.modifier {
                    Some(_) => memory::DMABUF,
                    None => memory::MEMFD,
                };

                requests.push(WmRequest::Transport {
                    key: self.key,
                    memory,
                });
            }
            Event::AllocateBuffers(request) => self.allocate(request, requests),
            Event::BuffersReady { n_buffers } => {
                self.slots = self
                    .slots
                    .reoffered(n_buffers as usize, self.pointer.enabled);
                self.buffers = Buffers::Ready;
                self.last_pts = None;
                self.profile_frame = None;
                self.pointer.resend_sprite();
                self.arm(now_ns, requests);
            }
            Event::BuffersCleared | Event::FormatCleared => {
                self.buffers = Buffers::Cleared;
                self.cycle_in_flight = false;
                self.slots.graph_cleared();
                self.last_published = None;
            }
            Event::Started => {
                self.running = true;
                self.last_pts = None;
                self.profile_frame = None;
                requests.push(WmRequest::Refresh { key: self.key });
                self.arm(now_ns, requests);
            }
            Event::Paused | Event::Suspended => {
                self.running = false;
                self.cycle_in_flight = false;
            }
            Event::ExtraViewer { mix_id, peer_id } => requests.push(WmRequest::ViewerAdded {
                key: self.key,
                viewer_id: mix_id,
                name: format!("PipeWire node {peer_id}"),
            }),
            Event::ExtraViewerGone { mix_id } => requests.push(WmRequest::ViewerRemoved {
                key: self.key,
                viewer_id: mix_id,
            }),
            Event::Failed(Error::VersionMismatch {
                what,
                expected,
                found,
            }) => {
                stilra_log::warn!(
                    "app",
                    "wm-portal: PipeWire version not supported: {what} is {found}, Stilra supports {expected}"
                );
                let daemon = self.node.as_ref().and_then(NodeLink::daemon_version);
                self.notice = Some(unsupported_notice(daemon, what, expected, found));
                self.end(Some(reason::VERSION), requests);
            }
            Event::Failed(error) => {
                stilra_log::warn!("app", "wm-portal: PipeWire node failed: {error:?}");
                self.end(Some(reason::ERROR), requests);
            }
            // ModifierChosen: wm offers only modifiers it can allocate
            // (LINEAR udmabuf); a pool it still refuses drops the modifier
            // in `alloc_failed`. The node handles memory, transport and
            // peers itself.
            _ => {}
        }
    }

    /// The node has a global: Start can reply.
    fn bound(&mut self, global_id: u32, serial: u64) {
        let Some(resolved) = &self.resolved else {
            return;
        };

        if self.phase == Phase::Live {
            return;
        }

        let stream = StreamInfo {
            node_id: global_id,
            serial,
            position: resolved.position,
            size: resolved.size,
            source_type: self.request.selection.source.source_type(),
        };

        self.phase = Phase::Live;
        stilra_app::profiling::milestone(
            "service:pipewire-bound",
            [self.key, u64::from(global_id), 0],
        );
        self.pending_start = Some(StreamEvent::Started {
            ticket: self.key,
            streams: vec![stream],
        });
    }
}

/// Notification body for a daemon whose release or shared-memory layout
/// Stilra refuses: names the release (`daemon`, [`abi::parse_version`]
/// encoding) and what differs.
fn unsupported_notice(daemon: Option<u32>, what: &str, expected: u32, found: u32) -> String {
    let release = daemon.map_or_else(|| "(unknown release)".into(), format_version);

    let detail = if what == abi::CORE_VERSION {
        format!(
            "Stilra supports PipeWire {} and later",
            format_version(expected)
        )
    } else {
        format!("{what} is {found}, Stilra supports {expected}")
    };

    format!(
        "PipeWire {release} uses an unsupported layout ({detail}). \
         Update Stilra or use a PipeWire release it supports."
    )
}

#[cfg(test)]
mod tests;
