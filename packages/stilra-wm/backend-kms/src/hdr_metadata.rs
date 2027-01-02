//! Runtime MaxFALL: a brightness change re-commits `HDR_OUTPUT_METADATA` without a modeset.

use super::head::Head;
use stilra_sys_display::drm;

impl Head<'_> {
    /// Re-commits the InfoFrame at SDR white `white` nits (times the brightness
    /// percentage). The driver is asked first with a test-only commit and the
    /// commit never allows a modeset; a refusal leaves the blob as it was and
    /// says why.
    pub(crate) fn recommit_max_fall(&mut self, white: u16) -> Result<(), String> {
        let hdr = self.plan.color.hdr.as_ref().ok_or("output is not in HDR")?;
        let bytes = hdr
            .metadata_with_white(white)
            .map_err(|error| error.to_string())?;
        let id = self
            .plan
            .props
            .iter()
            .find(|(_, key, _, _)| key == drm::HDR_OUTPUT_METADATA)
            .map(|(_, _, id, _)| *id)
            .ok_or("no HDR_OUTPUT_METADATA property")?;
        let card = &self.plan.card;
        let property = card
            .scalar_property(id)
            .map_err(|error| error.to_string())?;
        let blob = card
            .create_blob(&bytes)
            .map_err(|error| error.to_string())?;
        let mut request = card.atomic_request();
        let tried = request
            .set(self.plan.connector, &property, blob.into())
            .and_then(|()| request.commit(drm::TEST_ONLY, 0))
            .and_then(|()| request.commit(drm::NONBLOCK, 0));
        self.restore_color.committed(&self.plan.color, &tried);

        if let Err(error) = tried {
            if let Err(error) = card.destroy_blob(blob) {
                stilra_log::warn!("kms", "free a refused HDR metadata blob: {error}");
            }

            return Err(format!("driver refused ({error})"));
        }

        // Later modesets start from the new blob.
        if let Err(error) = self
            .initial
            .set(self.plan.connector, &property, blob.into())
        {
            stilra_log::warn!("kms", "keep the HDR metadata for later modesets: {error}");
        }

        self.blobs.replace_hdr(blob);

        if let Some(hdr) = self.plan.color.hdr.as_mut() {
            hdr.metadata = bytes;
        }

        Ok(())
    }
}
