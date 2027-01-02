pub(crate) mod dry_run;
pub(crate) mod session;
pub(crate) use dry_run::dry_run;
pub use session::Session;
pub(crate) use session::SessionLink;

/// Whether `token` belongs to a KMS evdev input device slot (excluding `1 << 55`
/// KMS control, hotplug, connector, resume, and secondary-head repaint tokens).
pub fn is_evdev_token(token: u64) -> bool {
    (wm_backend_loop::hotplug::INPUT_TOKEN_BASE..wm_backend_loop::hotplug::TOKEN).contains(&token)
}
