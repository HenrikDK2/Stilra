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
| `stilra_samba_admin::client` | `stilra_samba_client::client` |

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

## Rendering owners

The compositor supplies Vulkan types to the worker queue and renderer. These substitutions are resolved by Rust at compile time. The device owner retains its mappings, driver calls and thread-local early device. Worker targets alone cross threads.

[`Device::submit`](../../libs/platform/sys-vulkan-device/src/command.rs) returns `Ok(None)` when Vulkan reports an already-signaled empty submission. DMA-BUF, KMS and protocol paths that pass a fence descriptor require a kernel sync_file.

Run the shared-memory WM unit suite with the Nix Lavapipe manifest in `VK_DRIVER_FILES` and `VK_LOADER_LAYERS_DISABLE=*`. The greeter and direct-presentation pixel fixtures select Lavapipe explicitly.

| Previous type | Compositor type |
| --- | --- |
| `wm_buffer::shm::copies::ShmCopies` | `ShmCopies<Canvas>` |
| `wm_gpu::Renderer` | `Renderer<Canvas>` |
| `wm_effects::Scene<'a, Surface>` | `Scene<'a, Surface, Desktop>` |

The concrete canvas is `stilra_sys_vulkan::vk::Canvas`. For example, an isolated renderer test can request the CPU driver.

```rust
let renderer = wm_gpu::Selection::Software.open::<Canvas>("headless", (64, 48))?;
```

A worker queue starts empty without a device.

```rust
let copies = wm_buffer::shm::copies::ShmCopies::<Canvas>::default();
assert!(!copies.any_in_flight());
```

The scene uses only the model's visible floating stack.

```rust
fn top(model: &impl wm_core_api::workspace::FloatingStack) -> Option<u32> {
    model.stack().last()
}
```

## Files sharing

For shared records, use `stilra_samba_admin_api::Export` in place of `stilra_samba_admin::Export`. To inspect the running system, use `stilra_samba_client::enabled`, `stilra_samba_client::records` or `stilra_samba_client::client::view` in place of the corresponding `stilra_samba_admin` paths. The original helper still reexports these functions.

```rust
let configured = stilra_samba_client::enabled();
let listed = stilra_samba_client::records();
let visible_to_caller = stilra_samba_client::client::view();
```
