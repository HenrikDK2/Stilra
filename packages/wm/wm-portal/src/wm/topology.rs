//! Short-lived picker feeds answering [`WmRequest::QueryTopology`]: the feed
//! collects outputs and toplevels until its first `done`, reports one
//! [`CaptureEvent::Topology`] and is destroyed.
//!
//! [`WmRequest::QueryTopology`]: crate::capture::WmRequest::QueryTopology
use super::{State, WmEvent};
use crate::{
    capture::{CaptureEvent, Key, ToplevelInfo, Topology},
    protocol::share::{
        wm_share_picker_v1::{self, WmSharePickerV1},
        wm_share_v1::WmShareV1,
    },
};

use stilra_share_protocol::picker::{Output, OutputMode};

use std::collections::HashMap;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, backend::ObjectId};

/// Topology collected so far, per live picker object. Keyed by object so
/// two queries for one key never mix.
#[derive(Default)]
pub(super) struct TopologyFeeds {
    pending: HashMap<ObjectId, Topology>,
}

impl TopologyFeeds {
    pub(super) fn query(&mut self, share: &WmShareV1, queue: &QueueHandle<State>, key: Key) {
        let picker = share.get_picker(queue, key);

        self.pending.insert(picker.id(), Topology::default());
    }
}

impl Dispatch<WmSharePickerV1, Key> for State {
    fn event(
        state: &mut Self,
        picker: &WmSharePickerV1,
        event: wm_share_picker_v1::Event,
        key: &Key,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let feeds = &mut state.captures.feeds.pending;

        let Some(topology) = feeds.get_mut(&picker.id()) else {
            return;
        };

        match event {
            wm_share_picker_v1::Event::Output {
                name,
                x,
                y,
                width,
                height,
                scale,
                refresh_mhz,
                hdr,
            } => topology.outputs.set(Output::new(
                name,
                OutputMode {
                    x,
                    y,
                    width,
                    height,
                    scale,
                    refresh_mhz,
                    hdr: hdr != 0,
                },
            )),
            wm_share_picker_v1::Event::OutputRemoved { name } => {
                topology.outputs.remove(&name);
            }
            wm_share_picker_v1::Event::OutputTransform { name, transform } => {
                topology.outputs.set_transform(&name, transform);
            }
            wm_share_picker_v1::Event::Toplevel {
                handle,
                focus_serial,
                app_id,
                title,
                output,
                x,
                y,
                width,
                height,
                excluded_by,
                ..
            } => {
                topology
                    .toplevels
                    .retain(|toplevel| toplevel.handle != handle);

                topology.toplevels.push(ToplevelInfo {
                    handle,
                    focus_serial,
                    app_id,
                    title,
                    output,
                    x,
                    y,
                    width,
                    height,
                    excluded_by,
                });
            }
            wm_share_picker_v1::Event::ToplevelRemoved { handle } => {
                topology
                    .toplevels
                    .retain(|toplevel| toplevel.handle != handle);
            }
            wm_share_picker_v1::Event::Done => {
                let topology = feeds.remove(&picker.id()).unwrap_or_default();

                picker.destroy();

                state.events.push(WmEvent::Capture {
                    key: *key,
                    event: CaptureEvent::Topology(topology),
                });
            }
            _ => {}
        }
    }
}
