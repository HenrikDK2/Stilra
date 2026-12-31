use super::{Options, Result};
use stilra_sys_display::drm::{self, Properties};
use wm_settings::config::Vrr;

#[derive(Clone, Copy)]
pub enum Policy {
    Config(Vrr),
    Fullscreen,
}

impl Policy {
    pub fn cli(value: &str) -> Result<Self> {
        match value {
            "always" => Ok(Self::Config(Vrr::On)),
            "fullscreen" => Ok(Self::Fullscreen),
            _ => Vrr::parse(value)
                .map(Self::Config)
                .ok_or_else(|| "expected --vrr off|on|auto".into()),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Config(Vrr::Off) => "off",
            Self::Config(Vrr::On) => "on",
            Self::Config(Vrr::Auto) => "auto",
            Self::Fullscreen => "fullscreen",
        }
    }
}

fn policy(opts: &Options, name: &str, description: &str) -> Policy {
    opts.vrr_policy.unwrap_or_else(|| {
        let configured = wm_settings::config::monitor_settings(&opts.named, name, description)
            .and_then(|output| output.vrr);
        Policy::Config(configured.unwrap_or(opts.vrr_default))
    })
}

/// What the policy asks of the current fullscreen window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// `vrr = auto`: the window's content type is game.
    Game,
    /// `--vrr fullscreen`: the window allows adaptive sync (content type not photo or video).
    AdaptiveSync,
}

#[derive(Clone)]
pub struct Plan {
    policy: Policy,
    property: Option<u32>,
    capable: bool,
}

impl Plan {
    pub(super) fn new(
        opts: &Options,
        name: &str,
        description: &str,
        connector: &Properties,
        crtc: &Properties,
    ) -> Self {
        Self {
            policy: policy(opts, name, description),
            property: crtc.get(drm::VRR_ENABLED).map(|property| property.id),
            capable: connector
                .get(drm::VRR_CAPABLE)
                .is_some_and(|p| p.value != 0),
        }
    }

    pub fn fake(opts: &Options) -> Self {
        Self {
            policy: policy(opts, "WM-1", ""),
            property: Some(51),
            capable: true,
        }
    }

    pub fn print(&self) {
        let policy = self.policy.name();
        let value = u64::from(self.initial());

        match self.property {
            Some(id) => println!(
                "VRR {policy}: VRR_ENABLED id={id} value={value} capable={}",
                u8::from(self.capable)
            ),
            None => println!("VRR {policy}: missing VRR_ENABLED"),
        }
    }

    pub fn initial(&self) -> bool {
        self.capable && self.property.is_some() && matches!(self.policy, Policy::Config(Vrr::On))
    }

    /// Adaptive sync is on: the connector can and the policy asks for it. `wants` answers
    /// for the current fullscreen window (false without one).
    #[inline]
    pub fn enabled(&self, wants: impl FnOnce(Want) -> bool) -> bool {
        self.capable && self.property.is_some() && self.requested(wants)
    }

    #[inline]
    pub fn requested(&self, wants: impl FnOnce(Want) -> bool) -> bool {
        match self.policy {
            Policy::Config(Vrr::Off) => false,
            Policy::Config(Vrr::On) => true,
            Policy::Config(Vrr::Auto) => wants(Want::Game),
            Policy::Fullscreen => wants(Want::AdaptiveSync),
        }
    }
}

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn monitor_description_precedes_connector_vrr_and_cli_mode_still_wins() {
    use wm_settings::config::{Config, NamedOutput};

    let mut config = Config::default();
    let identifier = "ACM VRR 999";
    config.named_outputs = vec![
        NamedOutput {
            vrr: Some(Vrr::Off),
            ..NamedOutput::new("DP-1")
        },
        NamedOutput {
            vrr: Some(Vrr::On),
            ..NamedOutput::new(identifier)
        },
    ];
    let mut options = Options::default();
    options.configure("kms", &config).unwrap();
    assert!(matches!(
        policy(&options, "DP-1", identifier),
        Policy::Config(Vrr::On)
    ));
    assert!(matches!(
        policy(&options, "DP-2", identifier),
        Policy::Config(Vrr::On)
    ));
    assert!(matches!(
        policy(&options, "DP-1", ""),
        Policy::Config(Vrr::Off)
    ));
    options.vrr = Some("fullscreen".into());
    options.configure("kms", &config).unwrap();
    assert!(matches!(
        policy(&options, "DP-1", identifier),
        Policy::Fullscreen
    ));
}
