//! The HDR setting of a connector: mode precedence and the request it plans.

use super::{Options, hdr};

impl Options {
    /// The `hdr` mode of connector `name`: runtime choice, its `output NAME { hdr }`,
    /// `output { hdr }`, then `--hdr`; `None` follows the EDID.
    pub fn hdr_mode(&self, name: &str) -> Option<wm_settings::config::HdrMode> {
        use wm_settings::config::HdrMode;

        self.runtime_hdr
            .get(name)
            .copied()
            .or_else(|| {
                self.named
                    .iter()
                    .find(|output| output.name == name)
                    .and_then(|output| output.hdr)
            })
            .or(self.hdr_global)
            .or(self
                .hdr_flag
                .map(|on| if on { HdrMode::On } else { HdrMode::Off }))
    }

    /// HDR request for connector `name`; no setting is automatic for displays
    /// whose EDID reports PQ.
    pub fn hdr_request(&self, name: &str) -> hdr::Request {
        use wm_settings::config::HdrMode;

        if let Some(request) = self.hdr_candidate {
            return request;
        }

        match self.hdr_mode(name) {
            Some(HdrMode::On) => hdr::Request::On,
            Some(HdrMode::Off) => hdr::Request::Off,
            Some(HdrMode::Auto) => hdr::Request::Content {
                engaged: self.hdr_engaged.contains(name),
            },
            None => hdr::Request::Auto,
        }
    }

    /// Runs `plan` with every connector asking for `request`.
    pub fn with_request<T>(&mut self, request: hdr::Request, plan: impl FnOnce(&Self) -> T) -> T {
        let held = self.hdr_candidate.replace(request);
        let planned = plan(self);
        self.hdr_candidate = held;

        planned
    }

    /// Config reload: takes the settings that decide HDR signalling. A runtime
    /// `stilra hdr on|auto|off` holds until the config changes an `hdr`.
    pub fn reload_hdr(&mut self, config: &wm_settings::config::Config) {
        let requested = |named: &[wm_settings::config::NamedOutput], global| {
            (
                global,
                named
                    .iter()
                    .map(|output| (output.name.clone(), output.hdr))
                    .collect::<std::collections::BTreeMap<_, _>>(),
            )
        };

        if requested(&self.named, self.hdr_global) != requested(&config.named_outputs, config.hdr) {
            self.runtime_hdr.clear();
        }

        self.hdr_global = config.hdr;
        self.named.clone_from(&config.named_outputs);
        self.tuning = config.color.clone();
        self.hdr_overrides(config);
    }
}
