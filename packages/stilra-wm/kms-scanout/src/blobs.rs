//! Mode and HDR blobs are owned even while a session is still being prepared.
use std::io;
use stilra_sys_display::drm;

#[cfg(test)]
mod tests;

pub trait Device {
    fn mode(&self, mode: &drm::Mode) -> io::Result<u32>;
    fn metadata(&self, bytes: &[u8]) -> io::Result<u32>;
    fn destroy(&self, id: u32) -> io::Result<()>;
}

impl Device for drm::Card {
    fn mode(&self, mode: &drm::Mode) -> io::Result<u32> {
        self.mode_blob(mode)
    }

    fn metadata(&self, bytes: &[u8]) -> io::Result<u32> {
        self.create_blob(bytes)
    }

    fn destroy(&self, id: u32) -> io::Result<()> {
        self.destroy_blob(id)
    }
}

pub struct Blobs<D: Device = drm::Card> {
    device: D,
    ids: [Option<u32>; 2],
}

impl<D: Device> Blobs<D> {
    pub fn new(device: D, mode: &drm::Mode, metadata: Option<&[u8]>) -> io::Result<Self> {
        let mut blobs = Self {
            device,
            ids: [None, None],
        };
        blobs.ids[0] = Some(blobs.device.mode(mode)?);
        blobs.ids[1] = metadata
            .map(|bytes| blobs.device.metadata(bytes))
            .transpose()?;
        Ok(blobs)
    }

    pub fn mode(&self) -> u32 {
        self.ids[0].expect("prepared mode blob")
    }

    pub fn hdr(&self) -> u32 {
        self.ids[1].unwrap_or(0)
    }

    pub fn replace_hdr(&mut self, id: u32) {
        if let Some(old) = self.ids[1].replace(id)
            && let Err(error) = self.device.destroy(old)
        {
            stilra_log::warn!("kms", "destroying a replaced blob: {error}");
        }
    }
}

impl<D: Device> Drop for Blobs<D> {
    fn drop(&mut self) {
        for id in self.ids.into_iter().flatten() {
            if let Err(error) = self.device.destroy(id) {
                stilra_log::warn!("kms", "destroying a session blob: {error}");
            }
        }
    }
}
