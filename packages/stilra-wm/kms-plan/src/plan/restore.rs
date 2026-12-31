//! Restoring the connector: values saved before our first change, and the SDR fallback.
use super::Plan;

impl Plan {
    /// This plan re-reads a connector we already changed: the connector as it was
    /// before the first change, held by `old`, is what restoring must write.
    pub fn inherit_restore(&mut self, old: &Self) {
        self.color.inherit_previous(&old.color);
        self.previous_metadata.clone_from(&old.previous_metadata);
    }

    /// The driver refused the HDR modeset; the connector is committed as SDR.
    pub fn fall_back_to_sdr(&mut self, reason: String) {
        self.color.fall_back(reason);

        for setting in &self.color.settings {
            for (_, key, _, value) in &mut self.props {
                if key == setting.key {
                    *value = setting.value;
                }
            }
        }
    }

    /// Writes inherited originals. The caller tracks whether the committed hardware
    /// needs restoration; this plan may already describe an uncommitted replacement.
    pub fn restore_color(&self) -> std::io::Result<()> {
        let _stall = stilra_log::StallGuard::start("kms", "restore-color", 100);
        let mut request = self.card.atomic_request();
        // Recreate saved bytes: the old blob ID can expire after the first commit.
        let blob = self
            .previous_metadata
            .as_deref()
            .map(|b| self.card.create_blob(b))
            .transpose()?;
        let result = (|| {
            for p in &self.color.settings {
                let value = if p.key == stilra_sys_display::drm::HDR_OUTPUT_METADATA {
                    blob.unwrap_or(0).into()
                } else {
                    p.previous
                };
                request.set(self.connector, &self.card.scalar_property(p.id)?, value)?;
            }

            request.commit(stilra_sys_display::drm::ALLOW_MODESET, 0)
        })();

        if let Some(id) = blob {
            self.card.destroy_blob(id)?;
        }

        result
    }
}
