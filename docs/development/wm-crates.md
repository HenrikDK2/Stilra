# Compositor crate boundaries

Existing callers can keep the public paths on the left. For new callers, select the smaller dependency on the right when the operation is all they need. The compositor wires the concrete implementations together.

| Existing path | Direct import |
| --- | --- |
| `wm_core::damage`, `layout`, `keymap` | `wm_core_api::damage`, `layout`, `keymap` |
| `wm_core::config` | `wm_settings::config` |
| `wm_kms::phase`, `report` | `wm_kms_api::phase`, `report` |
| `wm_session::greeter`, `latency` | `wm_session_api::greeter`, `latency` |
| `wm_profile_report::private`, `trim` | `wm_profile_report_api::private`, `trim` |
| `stilra_sys_vulkan::vk::ScanoutImage` | `stilra_sys_vulkan_api::vk::ScanoutImage` |
| `stilra_samba_admin::client` | `stilra_samba_admin_api::client` |

A buffer can track damage without loading the desktop model.

```rust
let damage = wm_core_api::damage::Damage::full(5120, 1440);
assert!(!damage.is_empty());
```

A display with a frame in flight drains before it pauses.

```rust
let mut state = wm_kms_api::phase::Phase::Active;
state.pause(true);
assert!(state.drained());
```

The login handoff can check the greeter without starting session processes.

```rust
let last_disconnect = wm_session_api::greeter::disconnected_at();
```

See [thin crates](thin-crates.md) for graph checks.
