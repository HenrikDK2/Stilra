//! Submit the original UTF-8 bytes to the seat's selection, independently of field editing.
use super::{
    Arc, Clipboard, Dispatch, Proxy, QueueHandle, TextMime, WlDataDevice, WlDataDeviceManager,
    WlDataSource, wl_data_device, wl_data_source,
};

impl Clipboard {
    /// Submit an explicit copy action. Success reports a live Wayland selection request,
    /// not a later transfer to another application.
    pub fn copy<D: Dispatch<WlDataSource, Arc<[u8]>> + 'static>(
        &mut self,
        queue: &QueueHandle<D>,
        serial: u32,
        value: &str,
    ) -> bool {
        let Some(source) = offer_text(
            &self.manager,
            &self.device,
            queue,
            serial,
            value,
            std::convert::identity,
        ) else {
            return false;
        };
        if let Some(previous) = self.source.replace(source) {
            previous.destroy();
        }
        true
    }
}

/// For clients sharing a data device with file selection or drag and drop. Retain the
/// returned source as the selection owner until replacement or cancellation.
pub fn offer_text<D, P>(
    manager: &WlDataDeviceManager,
    device: &WlDataDevice,
    queue: &QueueHandle<D>,
    serial: u32,
    value: &str,
    payload: impl FnOnce(Arc<[u8]>) -> P,
) -> Option<WlDataSource>
where
    D: Dispatch<WlDataSource, P> + 'static,
    P: Send + Sync + 'static,
{
    if value.is_empty() || serial == 0 || !manager.is_alive() || !device.is_alive() {
        return None;
    }
    let source = manager.create_data_source(queue, payload(Arc::from(value.as_bytes())));
    for mime in TextMime::ALL {
        let request = wl_data_source::Request::Offer {
            mime_type: mime.name().into(),
        };
        if source.send_request(request).is_err() {
            source.destroy();
            return None;
        }
    }
    let request = wl_data_device::Request::SetSelection {
        source: Some(source.clone()),
        serial,
    };
    if device.send_request(request).is_err() {
        source.destroy();
        return None;
    }
    Some(source)
}

use crate::ui::widgets::CopyFeedback;

/// Short feedback for the latest user-initiated property copy. Schedule the deadline
/// alongside other UI timers and redraw once when `expire` returns true.
#[derive(Clone, Copy)]
pub struct CopyStatus<K>(Option<(K, CopyFeedback, u64)>);

impl<K> Default for CopyStatus<K> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: Copy + Eq> CopyStatus<K> {
    pub fn set(&mut self, key: K, success: bool, now: u64) {
        self.0 = Some((key, success.into(), now.saturating_add(1_500_000_000)));
    }

    pub fn feedback(&self) -> CopyFeedback {
        self.0
            .map_or(CopyFeedback::Idle, |(_, feedback, _)| feedback)
    }

    pub fn for_row(&self, key: K) -> CopyFeedback {
        self.0
            .filter(|(row, _, _)| *row == key)
            .map_or(CopyFeedback::Idle, |(_, feedback, _)| feedback)
    }

    pub fn deadline(&self) -> Option<u64> {
        self.0.map(|(_, _, deadline)| deadline)
    }

    pub fn expire(&mut self, now: u64) -> bool {
        self.0
            .take_if(|(_, _, deadline)| *deadline <= now)
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedback_follows_latest_copy_and_expires_once() {
        let mut status = CopyStatus::default();
        assert_eq!(status.deadline(), None);
        status.set(4, true, 10);
        assert_eq!(status.for_row(4), CopyFeedback::Copied);
        status.set(1, false, 20);
        assert_eq!(status.for_row(4), CopyFeedback::Idle);
        assert_eq!(status.feedback(), CopyFeedback::Failed);
        assert!(!status.expire(1_500_000_010));
        assert!(status.expire(1_500_000_020));
        assert!(!status.expire(1_500_000_021));
        assert_eq!(status.feedback(), CopyFeedback::Idle);
    }
}
