//! KMS facts for `stilra hdr report`: live property values and the committed metadata.

use super::Session;
use crate::ctl::report::{Facts, hex};
use stilra_sys_display::drm::{self, Properties};

fn rows(card: &drm::Card, props: &Properties) -> Vec<String> {
    props
        .iter()
        .map(|(name, p)| {
            let named = |value: u64| {
                p.enums
                    .iter()
                    .find(|(v, _)| *v == value)
                    .map_or(String::new(), |(_, n)| format!(" ({n})"))
            };

            match (p.kind(), name.as_str()) {
                ("blob", drm::HDR_OUTPUT_METADATA) => match card.property_blob(props, name) {
                    Ok(Some(bytes)) => format!("{name}=blob({}) {}", p.value, hex(&bytes)),
                    _ => format!("{name}=0"),
                },
                ("blob", _) => format!("{name}=blob({})", p.value),
                ("bitmask", _) => format!("{name}=0x{:x}", p.value),
                _ => format!("{name}={}{}", p.value, named(p.value)),
            }
        })
        .collect()
}

impl Session<'_> {
    /// Fills the KMS part of an HDR report from the device, read-only.
    pub(crate) fn report_facts(&self, facts: &mut Facts) {
        let plan = &self.plan;
        let card = &plan.card;
        facts.output.clone_from(&plan.name);
        facts.edid_source = "kms connector";
        facts.fallback = plan.color.fallback_reason().map(str::to_owned);
        facts.hdr = Some(plan.color.hdr.is_some());

        if let Ok(connector) = card.connector(plan.connector) {
            facts.edid = connector.edid.clone();
            facts.objects.push((
                format!("connector {} id {}", plan.name, plan.connector),
                rows(card, &connector.properties),
            ));
        }

        for (kind, id, label) in [
            (drm::CRTC, plan.crtc, "crtc"),
            (drm::PLANE, plan.plane, "primary plane"),
        ] {
            if let Ok(props) = card.properties(id, kind) {
                facts
                    .objects
                    .push((format!("{label} id {id}"), rows(card, &props)));
            }
        }

        if let Some(hdr) = &plan.color.hdr {
            facts.committed = Some(hdr.metadata.to_vec());
            facts.format = Some(String::from_utf8_lossy(&hdr.format.to_le_bytes()).into_owned());
        }
    }
}
