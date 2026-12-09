//! Facts of the live output for `hdr report`: display, monitor identity, state and DDC.

use super::{live::Live, report::Facts};
use std::path::PathBuf;

impl Live<'_, '_> {
    /// The facts that come from the display itself: the KMS session, else the fixture EDID.
    pub(super) fn facts(&self) -> Facts {
        let mut facts = Facts {
            output: self.connector(self.state.outputs.first().map_or("-", |o| o.name.as_str())),
            ..Facts::default()
        };

        if let Some(session) = self.kms.as_ref().and_then(|parts| parts.session.as_ref()) {
            session.report_facts(&mut facts);
        } else {
            facts.hdr = Some(self.state.output_color.is_some());
            let path = std::env::var_os("XDG_CONFIG_HOME")
                .map(|home| PathBuf::from(home).join("stilra/fixture.edid"));
            facts.edid = path.and_then(|path| std::fs::read(path).ok());
            facts.edid_source = if facts.edid.is_some() {
                "fixture.edid"
            } else {
                "none"
            };
        }

        facts
    }

    /// Identity, state file, the white source chain and the DDC reading of the output.
    pub(super) fn monitor_facts(&self, facts: &mut Facts) {
        let caps = facts
            .edid
            .as_deref()
            .and_then(|bytes| stilra_display::parse(bytes).ok());
        let id = stilra_display::MonitorId::new(
            caps.as_ref().map(stilra_display::EdidIdentity::of).as_ref(),
            &facts.output,
        );
        let path = super::persist::path(&id);
        let state = super::persist::load(&id);
        facts.monitor = Some(id.as_str().to_owned());
        facts.state_file = Some(match &path {
            Some(path) if path.is_file() => path.display().to_string(),
            Some(path) => format!("{} (absent)", path.display()),
            None => "none (no state directory)".to_owned(),
        });
        facts.state = Some(
            state
                .render()
                .lines()
                .skip(1)
                .collect::<Vec<_>>()
                .join("; "),
        );

        if let Some(inputs) = self.settings().map(|settings| settings.white_inputs()) {
            let show = |nits: Option<f64>| nits.map_or("-".to_owned(), |n| format!("{n:.0}"));
            facts.white_chain = Some(format!(
                "config={} state={} ddc={} edid={} default={}",
                show(inputs.configured),
                show(inputs.state),
                show(inputs.ddc),
                show(inputs.frame_average),
                stilra_display::DEFAULT_WHITE_NITS
            ));
        }

        let note = self
            .settings()
            .and_then(|settings| settings.monitor.ddc_note);

        facts.ddc = Some(if let Some(note) = note {
            note
        } else if self.kms.is_none() {
            "unavailable (no KMS output)".to_owned()
        } else {
            match stilra_sys::ddc::request(&facts.output) {
                stilra_sys::ddc::Reading::Pending => {
                    "pending (read runs in the background; run the report again)".to_owned()
                }
                stilra_sys::ddc::Reading::Done(Ok(b)) => format!(
                    "VCP 0x10 brightness {} of {} ({}%)",
                    b.value,
                    b.max,
                    u32::from(b.value) * 100 / u32::from(b.max)
                ),
                stilra_sys::ddc::Reading::Done(Err(reason)) => format!("unavailable ({reason})"),
            }
        });
    }
}
