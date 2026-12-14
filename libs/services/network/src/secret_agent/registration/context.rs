use super::super::{
    Job, Request, Secrets,
    openvpn::OpenVpn,
    profile::{Fields, Secret},
};

/// Keep the request as received while the active form and credentials evolve.
/// Credential snapshots retain the same erase-on-drop ownership as live values.
#[derive(PartialEq, Eq)]
pub(in crate::secret_agent) struct Context {
    fields: Fields,
    values: Secrets,
    vpn: Option<Secrets>,
    identity: Option<Secret>,
}

impl Context {
    pub(super) fn new(
        fields: &Fields,
        values: &Secrets,
        vpn: Option<&OpenVpn>,
        identity: Option<&str>,
    ) -> Self {
        Self {
            fields: fields.clone(),
            values: values.clone(),
            vpn: vpn.map(|vpn| vpn.data.clone()),
            identity: identity.map(Into::into),
        }
    }
}

impl Job {
    pub(super) fn same_request(&self, other: &Self) -> bool {
        let (Request::Get(left), Request::Get(right)) = (&self.request, &other.request) else {
            return false;
        };

        self.uuid == other.uuid
            && self.name == other.name
            && left.path == right.path
            && left.setting == right.setting
            && left.flags == right.flags
            && left.hints == right.hints
            && left.original == right.original
    }
}
