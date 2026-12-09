//! Runtime MaxFALL: `stilra hdr white` re-commits `HDR_OUTPUT_METADATA` without a modeset.

use super::Session;
use stilra_sys::drm;

impl Session<'_> {
    /// What the connector was last committed with: Colorspace, max bpc, the
    /// InfoFrame levels and the scanout format. Empty outside HDR.
    pub(crate) fn signalling(&self) -> Vec<String> {
        let Some(hdr) = self.plan.color.hdr.as_ref() else {
            return Vec::new();
        };

        let value = |name: &str| {
            self.plan
                .props
                .iter()
                .find(|(_, key, _, _)| key == name)
                .map_or("-".to_owned(), |(_, _, _, value)| value.to_string())
        };

        let word = |at: usize| u16::from_le_bytes([hdr.metadata[at], hdr.metadata[at + 1]]);
        let format = String::from_utf8_lossy(&hdr.format.to_le_bytes()).into_owned();

        vec![
            format!(
                "committed Colorspace={} (BT2020_RGB id {}) max bpc={}",
                value("Colorspace"),
                hdr.colorspace(),
                value("max bpc")
            ),
            format!(
                "committed InfoFrame max-mastering={} min-mastering={} MaxCLL={} MaxFALL={}",
                word(22),
                word(24),
                word(26),
                word(28)
            ),
            format!("committed framebuffer format {format}"),
        ]
    }

    /// Sets MaxFALL to `white` nits. The driver is asked first with a test-only commit;
    /// a refusal leaves the modeset blob as it was and says why.
    pub(crate) fn recommit_max_fall(&mut self, white: u16) -> Result<(), String> {
        let hdr = self.plan.color.hdr.as_ref().ok_or("output is not in HDR")?;
        let bytes = hdr.metadata_with_white(white)?;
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

        Ok(())
    }
}
