//! Runtime MaxFALL: `stilra hdr white` re-commits `HDR_OUTPUT_METADATA` without a modeset.

use super::{Session, plan::MetadataMode};
use stilra_sys::drm;

impl Session<'_> {
    /// What the connector was last committed with: Colorspace, max bpc, the
    /// InfoFrame levels and the scanout format; in SDR, why it is SDR (empty
    /// when HDR was never requested).
    pub(crate) fn signalling(&self) -> Vec<String> {
        self.plan.color.signalling(|name| {
            self.plan
                .props
                .iter()
                .find(|(_, key, _, _)| key == name)
                .map_or("-".to_owned(), |(_, _, _, value)| value.to_string())
        })
    }

    /// The runtime `hdr metadata` variant in force and the bytes last
    /// committed, `None` in SDR.
    pub(crate) fn committed_metadata(&self) -> Option<(MetadataMode, Vec<u8>)> {
        let hdr = self.plan.color.hdr.as_ref()?;

        Some((self.metadata_mode, hdr.metadata.to_vec()))
    }

    /// Sets MaxFALL from `white` nits (times the brightness percentage) in the
    /// variant in force.
    pub(crate) fn recommit_max_fall(&mut self, white: u16) -> Result<(), String> {
        self.recommit_metadata(self.metadata_mode, white)
    }

    /// Re-commits the InfoFrame as variant `mode` at SDR white `white` nits. The
    /// driver is asked first with a test-only commit and the commit never
    /// allows a modeset; a refusal leaves the blob and the variant as they
    /// were and says why.
    pub(crate) fn recommit_metadata(
        &mut self,
        mode: MetadataMode,
        white: u16,
    ) -> Result<(), String> {
        let hdr = self.plan.color.hdr.as_ref().ok_or("output is not in HDR")?;
        let bytes = hdr.metadata_variant(mode, white)?;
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
            .and_then(|()| request.commit(0, 0));

        if let Err(error) = tried {
            let _ = card.destroy_blob(blob);

            return Err(format!("driver refused ({error})"));
        }

        // Later modesets start from the new blob.
        let _ = self
            .initial
            .set(self.plan.connector, &property, blob.into());

        if let Some(old) = self.blobs[1].replace(blob) {
            let _ = self.plan.card.destroy_blob(old);
        }

        if let Some(hdr) = self.plan.color.hdr.as_mut() {
            hdr.metadata = bytes;
        }

        self.metadata_mode = mode;

        Ok(())
    }
}
