//! Facts of the live output for the HDR report: display, monitor identity and state.

use super::live::Live;
use std::path::PathBuf;
use wm_kms_api::report::Facts;

impl Live<'_, '_> {
    /// The facts that come from the display itself: the KMS session, else the fixture EDID.
    pub(super) fn facts(&self) -> Facts {
        let mut facts = Facts {
            output: (self.state.outputs.first()).map_or("-".to_owned(), |o| o.name.clone()),
            ..Facts::default()
        };

        if let Some(session) = self.kms.as_ref().and_then(|parts| parts.session.as_ref()) {
            session.report_facts(&mut facts);
        } else {
            facts.hdr = Some(self.state.render.output_color.is_some());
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

    /// Identity, state file and the white source chain of the output.
    pub(super) fn monitor_facts(&self, facts: &mut Facts) {
        let caps = facts
            .edid
            .as_deref()
            .and_then(|bytes| stilra_display::parse(bytes).ok());
        let id = stilra_display::MonitorId::new(
            caps.as_ref().map(stilra_display::EdidIdentity::of).as_ref(),
            &facts.output,
        );
        let path = wm_kms::persist::path(&id);
        let state = wm_kms::persist::load(&id);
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
                "config={} state={} edid={} default={}",
                show(inputs.configured),
                show(inputs.state),
                show(inputs.frame_average),
                stilra_display::DEFAULT_WHITE_NITS
            ));
        }
    }
}
