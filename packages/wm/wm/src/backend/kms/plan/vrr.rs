use super::{Options, Result};
use crate::{handlers::content_type::Kind, state::State};
use stilra_sys_display::drm::{self, Properties};
use wm_core::config::Vrr;

#[derive(Clone, Copy)]
pub(crate) enum Policy {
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

fn policy(opts: &Options, name: &str) -> Policy {
    opts.vrr_policy.unwrap_or_else(|| {
        let configured = opts
            .named
            .iter()
            .find(|output| output.name == name)
            .and_then(|output| output.vrr);
        Policy::Config(configured.unwrap_or(opts.vrr_default))
    })
}

pub(crate) struct Plan {
    policy: Policy,
    property: Option<u32>,
    capable: bool,
}

impl Plan {
    pub(in crate::backend::kms) fn new(
        opts: &Options,
        name: &str,
        connector: &Properties,
        crtc: &Properties,
    ) -> Self {
        Self {
            policy: policy(opts, name),
            property: crtc.get(drm::VRR_ENABLED).map(|property| property.id),
            capable: connector
                .get(drm::VRR_CAPABLE)
                .is_some_and(|p| p.value != 0),
        }
    }

    pub(in crate::backend::kms) fn fake(opts: &Options) -> Self {
        Self {
            policy: policy(opts, "WM-1"),
            property: Some(51),
            capable: true,
        }
    }

    pub(in crate::backend::kms) fn print(&self) {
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

    pub(in crate::backend::kms) fn initial(&self) -> bool {
        self.capable && self.property.is_some() && matches!(self.policy, Policy::Config(Vrr::On))
    }

    pub(in crate::backend::kms) fn enabled(&self, state: &State) -> bool {
        self.capable && self.property.is_some() && self.requested(state)
    }

    pub(in crate::backend::kms) fn requested(&self, state: &State) -> bool {
        match self.policy {
            Policy::Config(Vrr::Off) => false,
            Policy::Config(Vrr::On) => true,
            Policy::Config(Vrr::Auto) => state.model.current().is_some_and(|id| {
                state.model.fullscreen(id) && state.content_kind(id) == Kind::Game
            }),
            Policy::Fullscreen => state
                .model
                .current()
                .is_some_and(|id| state.model.fullscreen(id) && state.allows_adaptive_sync(id)),
        }
    }
}
