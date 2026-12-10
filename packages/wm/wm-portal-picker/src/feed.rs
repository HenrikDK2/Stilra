//! `wm_share_picker_v1`: the data feed behind the picker.
use super::{
    data::{Catalog, LastRegion, Toplevel, Visibility},
    session::State,
};

use stilra_share_protocol::client::wm_share_picker_v1::{self, ToplevelState, WmSharePickerV1};
use stilra_share_protocol::picker::{Output, OutputMode};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

#[derive(Default)]
pub struct Feed {
    pub object: Option<WmSharePickerV1>,
    pub catalog: Catalog,
    /// A batch ended (`done`) since the host last looked.
    pub changed: bool,
    /// The first batch arrived: painting before it would show an empty picker.
    pub seen: bool,
}

impl Dispatch<WmSharePickerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WmSharePickerV1,
        event: wm_share_picker_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let feed = &mut state.feed;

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
            } => feed.catalog.outputs.set(Output::new(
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
            wm_share_picker_v1::Event::OutputRemoved { name } => feed.catalog.outputs.remove(&name),
            wm_share_picker_v1::Event::OutputTransform { name, transform } => {
                feed.catalog.outputs.set_transform(&name, transform);
            }
            wm_share_picker_v1::Event::Toplevel {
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
                excluded_by,
            } => feed.catalog.set_toplevel(Toplevel {
                handle,
                focus_serial,
                app_id,
                title,
                workspace,
                state: visibility(shown),
                output,
                x,
                y,
                width,
                height,
                excluded_by,
            }),
            wm_share_picker_v1::Event::ToplevelRemoved { handle } => {
                feed.catalog.remove_toplevel(handle)
            }
            wm_share_picker_v1::Event::LastRegion {
                output,
                x,
                y,
                width,
                height,
            } => {
                feed.catalog.last_region = (width > 0 && height > 0).then_some(LastRegion {
                    output,
                    x,
                    y,
                    width,
                    height,
                })
            }
            wm_share_picker_v1::Event::Done => {
                feed.changed = true;
                feed.seen = true;
            }
            // Events from a newer protocol revision.
            _ => {}
        }
    }
}

fn visibility(state: WEnum<ToplevelState>) -> Visibility {
    match state {
        WEnum::Value(ToplevelState::OtherWorkspace) => Visibility::OtherWorkspace,
        WEnum::Value(ToplevelState::Minimized) => Visibility::Minimized,
        _ => Visibility::Visible,
    }
}
