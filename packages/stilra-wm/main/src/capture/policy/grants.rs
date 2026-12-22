//! What a client's saved and per-connection answers allow.
use super::{Grant, Origin, Policy, Remember, saved};
use std::sync::atomic::Ordering;
use wayland_server::Client;

impl Policy {
    /// Zero-syscall cache key for a client's cursor policy verdict.
    pub(crate) fn cursor_cache_key(
        &self,
        client: &Client,
        has_portal: bool,
    ) -> (u64, bool, bool, bool) {
        let (denied, conn_allowed) = client
            .get_data::<Origin>()
            .map_or((false, false), |origin| {
                (
                    origin.denied.load(Ordering::Relaxed),
                    origin.allowed_for_connection(Grant::Cursor),
                )
            });
        (self.generation, denied, conn_allowed, has_portal)
    }

    pub(crate) fn save(&mut self, origin: &Origin) {
        if self.remember == Remember::Never
            || origin.sandbox.is_some()
            || !saved::recordable(&origin.exe)
        {
            return;
        }
        let Some(image) = origin.image() else { return };
        if self.saved.contains(image) {
            return;
        }
        self.saved.retain(|saved| saved.path != image.path);
        self.saved.push(image.clone());
        self.generation = self.generation.wrapping_add(1);

        if let Some(path) = &self.file
            && let Err(error) = saved::append(path, image)
        {
            stilra_log::warn!("app", "share-direct save failed: {error}");
        }
    }
}
