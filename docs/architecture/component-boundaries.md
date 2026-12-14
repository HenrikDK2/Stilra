# Component boundaries

Shared APIs own common mechanisms and invariants; component crates own desktop policy. [Ownership map](architecture.md#layout).

## Constraints

| Boundary | Contract |
| --- | --- |
| Components | Packages depend on their own component and libraries. Source includes do not cross component boundaries. Extracted `wm-*` crates use lower compositor tiers, never `wm`. |
| Libraries and tools | Libraries depend on their own or lower layers; tools depend only on other tools. [Crate graph](../../tools/dev/src/checks/crates.rs) lists the layer order and test-harness exceptions. |
| Unsafe | Safe wrappers live in `sys`, `sys-display`, `sys-profiling`, `sys-pixels` and `sys-vulkan`. `sys` and `sys-pixels` are leaves; the others use `sys` alone. Workspace `unsafe_code = "deny"`; explicit test exceptions live in the [unsafe scan](../../tools/dev/src/checks/crates_scan.rs). |
| Shared UI | `stilra-ui` owns reusable layout, paint, input, focus and transitions; apps provide state/actions. [Client API](app-api.md) and [design language](design-language.md) describe the boundary. |
| Sockets | [`stilra_os::private_socket`](../../libs/platform/os/src/private_socket.rs) binds mode-0600 sockets in owner-only directories. Bounded UTF-8 decoding is shared; transport and reply shape remain specific to each socket. |
| Test interfaces | Virtual clock, `WM_TEST_*` and fixture overrides require `stilra-sys/test-switches`; they are absent from shipped builds. [Source/binary check](../../tools/dev/src/checks/switches.rs). |
| Rendering | Vulkan GPU, then lavapipe; neither available is fatal with a `VK_ADD_DRIVER_FILES` diagnostic. Nix tests use lavapipe. [Renderer contract](../behavior/behavior-backends.md#renderer-selection-and-recovery). |
| Third-party code | The dependency set and retained in-tree implementations follow the [dependency boundary](dependencies.md). |

## Source checks

These are existing repository constraints, separate from runtime behavior.

| Check | Contract |
| --- | --- |
| Size | Files ≤300 code lines; functions ≤100; complexity ≤25, nesting ≤6, arguments ≤6. Named exceptions are recorded in [check data](../../scripts/checks/); the 25,000-line crate target is advisory. [Clippy limits](../../.cargo/clippy.toml). |
| Names and formatting | Rustfmt owns formatting. `check-quality` checks API/test names against its recorded baseline. |
| Errors | I/O edges use `io::Result`; matched errors are typed; CLI argument errors may be strings. Public product `Result<_, String>` occurrences are bounded by `error-result-baseline`; app/Files reject `Box<dyn Error>`. |
| Messages | Operator messages use `stilra-log`. Non-CLI `println!`/`eprintln!` is restricted; existing below-log exceptions are retained. Test/measurement markers require test switches. |
| Stored artifacts | `check-guards` restricts tracked images, dumps, archives, traces and videos to named product/test assets. Captured frames use `<target>/journey-shots/`. |

## Preferences

Durable preferences use native config and `programs.stilra.settings`, preserving other values across restart. Credentials, service records and transient state remain with their owning services. [Config sources](../behavior/behavior-config.md#sources-and-precedence) · [State ownership](../behavior/behavior-session.md#state-across-restarts).
