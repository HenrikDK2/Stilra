//! Capture requests on `wm_share_v1`: picker feed, sources and session
//! creation with its first negotiation.
use super::{
    wm::{
        WmState,
        protocol::{
            wm_share_picker_v1::{self, WmSharePickerV1},
            wm_share_session_v1::WmShareSessionV1,
            wm_share_source_v1::{self, WmShareSourceV1},
            wm_share_v1,
        },
    },
    wm_capture::{CaptureConfig, FORMAT_XRGB8888, SessionLink, SessionRecord, SourceSpec},
};

use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, New, Resource};

/// Fixed geometry and workspace of every fake toplevel.
const TOPLEVEL_WORKSPACE: u32 = 1;
const TOPLEVEL_WIDTH: u32 = 960;
const TOPLEVEL_HEIGHT: u32 = 540;

/// Handles every `wm_share_v1` request the grant mirror does not.
pub(super) fn share_request(
    state: &mut WmState,
    request: wm_share_v1::Request,
    data_init: &mut DataInit<'_, WmState>,
) {
    match request {
        wm_share_v1::Request::GetPicker { id } => {
            let picker = data_init.init(id, ());

            state.capture.pickers += 1;
            send_picker(&picker, &state.capture.config);
        }
        wm_share_v1::Request::CreateSession {
            id,
            source,
            cursor_mode,
            size_mode,
            stream_width,
            stream_height,
            app_id,
            label,
        } => {
            let record = SessionRecord {
                source: source_spec(&source),
                cursor_mode: u32::from(cursor_mode),
                size_mode: u32::from(size_mode),
                stream_width,
                stream_height,
                app_id,
                label,
                stopped: None,
                refreshes: 0,
                pauses: Vec::new(),
                viewers_added: Vec::new(),
                viewers_removed: Vec::new(),
                transports: Vec::new(),
                retargets: Vec::new(),
                pools: Vec::new(),
                armed: Vec::new(),
                stale_captures: 0,
            };

            create_session(state, id, record, data_init);
        }
        wm_share_v1::Request::SetPrivate { on } => state.capture.private.push(on),
        wm_share_v1::Request::Destroy => {}
        source_request => create_source(state, source_request, data_init),
    }
}

/// Every output and toplevel, an empty last region, then done.
fn send_picker(picker: &WmSharePickerV1, config: &CaptureConfig) {
    for output in &config.outputs {
        picker.output(
            output.name.clone(),
            output.x,
            output.y,
            output.width,
            output.height,
            output.scale,
            output.refresh_mhz,
            output.hdr,
        );
    }

    for toplevel in &config.toplevels {
        picker.toplevel(
            toplevel.handle,
            toplevel.focus_serial,
            toplevel.app_id.clone(),
            toplevel.title.clone(),
            TOPLEVEL_WORKSPACE,
            wm_share_picker_v1::ToplevelState::Visible,
            toplevel.output.clone(),
            0,
            0,
            TOPLEVEL_WIDTH,
            TOPLEVEL_HEIGHT,
            String::new(),
        );
    }

    picker.last_region(String::new(), 0, 0, 0, 0);
    picker.done();
}

pub(super) fn source_spec(source: &WmShareSourceV1) -> SourceSpec {
    source
        .data::<SourceSpec>()
        .expect("source created by the fake wm")
        .clone()
}

fn create_source(
    state: &mut WmState,
    request: wm_share_v1::Request,
    data_init: &mut DataInit<'_, WmState>,
) {
    let (id, spec) = match request {
        wm_share_v1::Request::OutputSource { id, output } => {
            (id, SourceSpec::Output { name: output })
        }
        wm_share_v1::Request::ToplevelSource { id, handle } => {
            (id, SourceSpec::Toplevel { handle })
        }
        wm_share_v1::Request::RegionSource {
            id,
            output,
            x,
            y,
            width,
            height,
            pin_toplevel,
        } => {
            let spec = SourceSpec::Region {
                output,
                x,
                y,
                width,
                height,
                pin: pin_toplevel,
            };

            (id, spec)
        }
        wm_share_v1::Request::UltrawideSource { id, output, part } => {
            let part = u32::from(part);

            (id, SourceSpec::Ultrawide { output, part })
        }
        wm_share_v1::Request::SwitchableSource { id, initial } => {
            (id, SourceSpec::Switchable(Box::new(source_spec(&initial))))
        }
        wm_share_v1::Request::ThumbnailSource {
            id,
            source,
            max_width,
            max_height,
        } => {
            let spec = SourceSpec::Thumbnail {
                source: Box::new(source_spec(&source)),
                max_width,
                max_height,
            };

            (id, spec)
        }
        wm_share_v1::Request::StillSource { id, source } => {
            (id, SourceSpec::Still(Box::new(source_spec(&source))))
        }
        other => panic!("unexpected wm_share_v1 request {other:?}"),
    };

    state.capture.sources.push(spec.clone());
    data_init.init(id, spec);
}

fn create_session(
    state: &mut WmState,
    id: New<WmShareSessionV1>,
    record: SessionRecord,
    data_init: &mut DataInit<'_, WmState>,
) {
    let index = state.capture.sessions.len();
    let resource = data_init.init(id, index);
    let mut link = SessionLink {
        resource,
        serial: 0,
        pool: None,
        next_pool: 0,
        seq: 0,
        inert: false,
    };

    negotiate(&mut link, &state.capture.config);
    state.capture.sessions.push(record);
    state.capture.links.push(link);
}

/// Sends constraints, format, policy and done with the next serial.
pub(super) fn negotiate(link: &mut SessionLink, config: &CaptureConfig) {
    let constraints = config.constraints;

    link.serial += 1;
    link.resource.constraints(
        constraints.stream_width,
        constraints.stream_height,
        constraints.max_width,
        constraints.max_height,
    );
    link.resource.format(FORMAT_XRGB8888);

    for fourcc in &config.extra_formats {
        link.resource.format(*fourcc);
    }

    link.resource.policy(0, config.keepalive_ms);
    link.resource.done(link.serial);
}

impl Dispatch<WmShareSourceV1, SourceSpec> for WmState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmShareSourceV1,
        request: wm_share_source_v1::Request,
        _: &SourceSpec,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let wm_share_source_v1::Request::Destroy = request else {
            return;
        };
    }
}

impl Dispatch<WmSharePickerV1, ()> for WmState {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmSharePickerV1,
        request: wm_share_picker_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let wm_share_picker_v1::Request::Destroy = request else {
            return;
        };
    }
}
