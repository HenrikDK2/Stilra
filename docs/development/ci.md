# What CI runs

Which pipelines run when, and what they cover. Costs and job layout: [CI costs](ci-performance.md).

## On `dev` pushes

[Fast](../../.github/workflows/fast.yml) checks fmt, Clippy, policy, affected tests, WM `unit` and the lint cache. Its docs job runs `check-docs` and `check-docs-sync --base origin/main`.

`stilra-dev affected --units` runs the affected packages with a fixed nextest unit filter. `check-test-list` validates the filter against the workspace inventory. Fast CI uses pinned Nix Lavapipe so WM pixel tests can export Vulkan semaphore FDs.

## On `staging` pushes and manual dispatch

[CI](../../.github/workflows/ci.yml) is one pipeline; PR checks reuse its run on the same commit. It covers docs, policy, lints, tool and desktop tests, packages, portal settings, `just smoke-de` journeys in Bubblewrap, compositor reliability (Vulkan on Nix Mesa; apt's lacks semaphore fds), [WM pixels](wm-pixels.md), NixOS sessions, advisories and fuzzing. Desktop jobs include Files addresses, discovery and mounts, Polkit, panel history and notifications.

- Docs-only pushes run only the docs checks.
- The Vulkan resource job rejects skipped [HDR tests](testing.md#hdr) on Nix Mesa, including ultrawide repairs and scaled ten-bit popups.
- A running pipeline is never cancelled: a newer push waits and replaces any older waiting one.
- `toplevel-eval` evaluates a full NixOS system with every Stilra module, Samba and wsdd enabled, so a module reading a missing option fails before main.
- The final `ci` job gates promotion: `promote-staging` then fast-forwards main.

## Outside CI

- Scanout on [hardware](testing.md#hardware); owners run [hardware checks](hardware-checks.md).
- A daily [drift run](upstream-pins.md) checks hand-written upstream ABIs against newer nixpkgs.
- [Flaky tests](../../.github/workflows/flaky-tests.yml) reruns all tests nightly on `staging`, non-blocking.
- The [stress VM](testing.md) (branch stress, [hidden windows](hidden-workspaces.md), memory).
