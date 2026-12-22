//! `zwp_linux_buffer_params_v1`: collects a buffer's planes and makes the buffer.
use super::*;
use params::{Request, ZwpLinuxBufferParamsV1};
use std::sync::Mutex;
use wm_buffer::dmabuf::{Descriptor, Error, Plane, Slots};

/// One parameters object: its planes, and the client's descriptor count.
pub(super) struct Planes(Mutex<Slots>, Account);

impl Planes {
    pub(super) fn new(account: Account) -> Self {
        Self(Mutex::default(), account)
    }
}

impl Dispatch<ZwpLinuxBufferParamsV1, Planes> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        obj: &ZwpLinuxBufferParamsV1,
        req: Request,
        data: &Planes,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let formats = state.render.copier.accepted_formats();
        let mut slots = data.0.lock().unwrap();

        let (id, width, height, format, flags) = match req {
            Request::Add {
                fd,
                plane_idx,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
            } => {
                let Some(permit) = Descriptor::charge(&data.1) else {
                    client.kill(
                        dh,
                        wayland_server::backend::protocol::ProtocolError {
                            code: 2,
                            object_id: 1,
                            object_interface: "wl_display".into(),
                            message: "dma-buf descriptor limit".into(),
                        },
                    );
                    return;
                };

                if let Err(error) = slots.add(
                    plane_idx,
                    Plane {
                        permit,
                        fd,
                        offset,
                        stride,
                        modifier: u64::from(modifier_hi) << 32 | u64::from(modifier_lo),
                    },
                    formats,
                ) {
                    obj.post_error(error, "invalid dma-buf plane")
                }
                return;
            }
            Request::Create {
                width,
                height,
                format,
                flags,
            } => (None, width, height, format, flags),
            Request::CreateImmed {
                buffer_id,
                width,
                height,
                format,
                flags,
            } => (Some(buffer_id), width, height, format, flags),
            _ => return,
        };

        let log = stilra_log::enabled(stilra_log::Level::Warn, "dmabuf").then(|| {
            (
                slots.planes().next().map(|plane| plane.modifier),
                slots.planes().count(),
            )
        });
        let cpu_fallback = state.render.copier.unavailable();
        let result = slots.create((width, height), format, flags, cpu_fallback, formats);

        if let Some(layout) = log {
            log_import_failure(client, format, layout, &result);
        }

        match (id, result) {
            (_, Err(error)) => obj.post_error(error, "invalid dma-buf parameters"),
            (Some(_), Ok(Err(_))) => {
                obj.post_error(Error::InvalidWlBuffer, "dma-buf import failed");
            }
            (None, Ok(Err(_))) => obj.failed(),
            (Some(id), Ok(Ok(image))) => {
                init.init(id, image);
            }
            (None, Ok(Ok(image))) => {
                match client.create_resource::<wl_buffer::WlBuffer, _, State>(dh, 1, image) {
                    Ok(buffer) => obj.created(&buffer),
                    Err(_) => obj.failed(),
                }
            }
        }
    }
}

fn log_import_failure(
    client: &Client,
    format: u32,
    (modifier, planes): (Option<u64>, usize),
    result: &Result<Result<Image, &'static str>, Error>,
) {
    let reason: std::borrow::Cow<'_, str> = match result {
        Err(error) => format!("{error:?}").into(),
        Ok(Err(reason)) => (*reason).into(),
        Ok(Ok(_)) => return,
    };

    stilra_log::warn!(
        "dmabuf",
        client = client.id(),
        format = format.to_le_bytes(),
        modifier = modifier,
        planes = planes,
        "dma-buf import failed: {reason}"
    );
}

impl Dispatch<wl_buffer::WlBuffer, Image> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Request,
        _: &Image,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        buffer: &wl_buffer::WlBuffer,
        _: &Image,
    ) {
        state.forget_dmabuf_import(buffer);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
