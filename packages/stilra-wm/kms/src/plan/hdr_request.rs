//! The HDR setting of a connector: mode precedence and the request it plans.

use super::{Options, hdr};
use wm_settings::config::{HdrMode, NamedOutput, monitor_settings};

fn configured(
    named: &[NamedOutput],
    global: Option<HdrMode>,
    name: &str,
    description: &str,
) -> Option<HdrMode> {
    monitor_settings(named, name, description)
        .and_then(|output| output.hdr)
        .or(global)
}

impl Options {
    /// Updates the monitor identity used by live requests and status on this connector.
    pub fn note_monitor(&mut self, name: &str, description: &str) {
        self.monitor_descriptions
            .insert(name.to_owned(), description.to_owned());
    }

    fn description(&self, name: &str) -> &str {
        self.monitor_descriptions
            .get(name)
            .map_or("", String::as_str)
    }

    /// The HDR mode of a running output, resolved with the monitor's identity.
    pub fn hdr_mode(&self, name: &str) -> Option<HdrMode> {
        self.mode_on(name, self.description(name))
    }

    fn mode_on(&self, name: &str, description: &str) -> Option<HdrMode> {
        self.runtime_hdr
            .get(name)
            .copied()
            .or_else(|| configured(&self.named, self.hdr_global, name, description))
            .or(self
                .hdr_flag
                .map(|on| if on { HdrMode::On } else { HdrMode::Off }))
    }

    /// HDR request for connector `name`; no setting is automatic for displays
    /// whose EDID reports PQ.
    pub fn hdr_request(&self, name: &str) -> hdr::Request {
        self.hdr_request_for(name, self.description(name))
    }

    pub(super) fn hdr_request_for(&self, name: &str, description: &str) -> hdr::Request {
        if let Some(request) = self.hdr_candidate {
            return request;
        }

        match self.mode_on(name, description) {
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
        let descriptions = &self.monitor_descriptions;
        self.runtime_hdr.retain(|name, _| {
            let description = descriptions.get(name).map_or("", String::as_str);
            configured(&self.named, self.hdr_global, name, description)
                == configured(&config.named_outputs, config.hdr, name, description)
        });

        self.hdr_global = config.hdr;
        self.named.clone_from(&config.named_outputs);
        self.tuning = config.color.clone();
        self.hdr_overrides(config);
    }
}
