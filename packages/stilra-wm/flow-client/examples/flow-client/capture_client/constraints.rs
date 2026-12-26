use super::*;

#[derive(Default)]
pub(super) struct Offer {
    size: Option<(u32, u32)>,
    shm_xrgb: bool,
    dmabuf_xr24: bool,
}

impl Capture {
    fn finish_offer(&mut self) {
        self.current = Some(std::mem::take(&mut self.pending));
    }

    pub(super) fn size(&self) -> Result<Option<(u32, u32)>, Box<dyn std::error::Error>> {
        if self.stopped {
            return Ok(None);
        }

        let offer = self.current.as_ref().ok_or("missing constraints")?;
        let (width, height) = offer.size.ok_or("no buffer size")?;
        harness::image_bytes(width as i32, height as i32)?;
        if !offer.shm_xrgb || !offer.dmabuf_xr24 {
            return Err("missing required XRGB8888 shm or linear XR24 dma-buf".into());
        }

        Ok(Some((width, height)))
    }
}

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for Capture {
    fn event(
        state: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        event: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            session::Event::BufferSize { width, height } => {
                state.pending.size = Some((width, height))
            }
            session::Event::ShmFormat { format } => {
                state.pending.shm_xrgb |=
                    format == wayland_client::WEnum::Value(wl_shm::Format::Xrgb8888);
            }
            session::Event::DmabufFormat { format, modifiers } => {
                let linear = modifiers
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|modifier| u64::from_ne_bytes(*modifier) == 0);
                state.pending.dmabuf_xr24 |= format == XR24 && linear;
            }
            session::Event::Done => state.finish_offer(),
            session::Event::Stopped => {
                state.stopped = true;
            }
            _ => {}
        }
    }
}

#[test]
fn stop_precedes_geometry_and_complete_batches_replace_old_formats() {
    let mut capture = Capture {
        stopped: true,
        ..Default::default()
    };
    assert_eq!(capture.size().unwrap(), None);
    capture.stopped = false;
    capture.pending = Offer {
        size: Some((10, 20)),
        shm_xrgb: true,
        dmabuf_xr24: true,
    };
    capture.finish_offer();
    capture.pending.size = Some((20, 30));
    assert_eq!(capture.size().unwrap(), Some((10, 20)));
    capture.finish_offer();
    assert!(capture.size().is_err());
    capture.pending = Offer {
        size: Some((20, 30)),
        shm_xrgb: true,
        dmabuf_xr24: true,
    };
    capture.finish_offer();
    assert_eq!(capture.size().unwrap(), Some((20, 30)));
}
