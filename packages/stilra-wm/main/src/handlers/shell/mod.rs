pub(crate) mod activation;
pub(super) mod decoration;
pub(crate) mod foreign_toplevel;
pub(super) mod foreign_toplevel_list;
pub(super) mod layer_shell;
pub(super) mod positioner;
pub(super) mod toplevel;
pub(crate) mod toplevel_icon;
pub(super) mod toplevel_tag;
pub(super) mod xdg_dialog;
pub(crate) mod xdg_foreign;
pub(super) mod xdg_shell;
pub(super) mod xwayland_shell;

/// What desktop programs see of the windows, and the sandboxes that see less.
#[derive(Default)]
pub(crate) struct ShellState {
    pub(crate) foreign: foreign_toplevel::Lists,
    pub(crate) links: xdg_foreign::Registry,
    pub(crate) activation: activation::Activation,
    pub(crate) icons: toplevel_icon::ToplevelIcons,
    pub(crate) security: super::security_context::Listeners,
}
