//! Picker events: the outputs, toplevels and last region a picker batch lists.
use wayland_client::{Connection, Dispatch, QueueHandle};

use super::Portal;
use super::protocol::wm_share_picker_v1::{self as picker, WmSharePickerV1};

/// What the first picker batch listed, formatted for the `picker` reply.
#[derive(Default)]
pub(super) struct PickerView {
    pub(super) outputs: Vec<String>,
    pub(super) toplevels: Vec<String>,
    pub(super) last_region: String,
    /// Picker `done` events received; batches after the first become `poll` events.
    pub(super) batches: u32,
}

impl Dispatch<WmSharePickerV1, ()> for Portal {
    fn event(
        state: &mut Self,
        _: &WmSharePickerV1,
        event: picker::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(view) = state.picker.as_mut() else {
            return;
        };

        match event {
            picker::Event::Output {
                name,
                x,
                y,
                width,
                height,
                scale,
                refresh_mhz,
                hdr,
            } => view.outputs.push(format!(
                "{name}:{x},{y},{width},{height}:{scale}:{refresh_mhz}:{hdr}"
            )),
            picker::Event::Toplevel {
                handle,
                focus_serial,
                app_id,
                title,
                workspace,
                state: shown,
                output,
                x,
                y,
                width,
                height,
                ..
            } => {
                let shown = u32::from(shown);

                view.toplevels.push(format!(
                    "{handle}:{focus_serial}:{app_id}:{title}:{workspace}:{shown}:{output}:\
                     {x},{y},{width},{height}"
                ));
            }
            picker::Event::LastRegion {
                output,
                x,
                y,
                width,
                height,
            } => view.last_region = format!("{output}:{x},{y},{width},{height}"),
            picker::Event::Done => {
                view.batches += 1;

                if view.batches > 1 {
                    state.events.push("picker-batch".to_owned());
                }
            }
            _ => {}
        }
    }
}
