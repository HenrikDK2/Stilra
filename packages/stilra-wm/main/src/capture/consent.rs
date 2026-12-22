use super::policy::Policy;

/// Who may capture the screen: the owner's choices and the open share pickers.
pub(crate) struct Consent {
    pub(crate) share: crate::handlers::share::Share,
    pub(crate) policy: Policy,
}

impl Consent {
    pub(crate) fn load() -> Self {
        Self {
            share: Default::default(),
            policy: Policy::load(),
        }
    }
}
