# Foundation crates

The existing imports stay valid. Choose a narrower dependency for code that needs only one family of operations. Each implementation and its tests live together. See [thin crates](thin-crates.md).

| Existing name | Direct owner |
| --- | --- |
| `stilra_os::file_uri` | `stilra_file_uri` |
| `stilra_os::file_tree`, `permissions`, `filename`, `mountinfo`, `archive`, `file_usage` | `stilra_os_files`, same module |
| `stilra_os::random`, `base64`, `sha256` | `stilra_os_api`, same module |
| `stilra_trace::profile::resources` | `stilra_trace_resources::resources` |
| `stilra_sys::time`, `eventfd`, `file_limit` | `stilra_sys_runtime`, same module |
| `stilra_sys::memory`, `shared_mapping`, `inherit` | `stilra_sys_mapping`, same module |
| `stilra_network::Identity`, `Ssid`, `Connectivity` | `stilra_network_api`, same type |
| `stilra_network::Network` | `stilra_network_client::Network` |
| `stilra_dbus::Message` | `stilra_dbus_wire::Message` |
| `stilra_pipewire::protocol` | `stilra_pipewire_codec::protocol` |

For example, decode an existing URI without linking the directory walker.

```rust
use stilra_file_uri::decode;
let path = decode("file:///tmp/picture.png");
```

Look up a private configuration path without handling file transfers.

```rust
let home = stilra_os_api::xdg::config_home();
```

Read profiler overhead without starting a recording.

```rust
let cost = stilra_trace_resources::resources::overhead();
```
