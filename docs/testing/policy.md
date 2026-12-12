# Test policy

## Shape
- Real input → visible result: Rust `libs/support/journey` (tier 1: private compositor/buses, virtual clock), `libs/support/journey-boot` (tier 2: real session). [Commands](journey.md#agent-quick-reference). Unit tests only for unreachable edges: hostile/malformed input, overflow, limits, races, errors. No synthetic layout/constant assertions or restated current behavior.
- Name risks: journey `Meta.risk` ≥4 words; `#[test]` name ≥2 words describing behavior, never `works`. Unnamed risks can't be judged/kept/deleted. `check-guards` (risk), `check-quality` (`vague-test-name`).
- Virtual time; wait on events via `until`/`until_frame`, not real time/timeout-driven frames. Clock only with `test-switches`; no slow/flaky sleeps (`check-vclock`).
- Private sandbox/sockets/buses/dirs; no real display/input, network, Nix or live desktop. Unexpected warnings/errors fail.

## Nothing stored
No images, frame dumps, .trace, profile bundles, zips or plans in git. Fresh `journey.shot(name)` → `<target>/journey-shots/<case>/`; findings/numbers in commit bodies, scratch plans `.target/`. Decoder inputs/demo wallpaper: named exceptions with reasons in `check-guards`. Inspect fresh shots, not stored references.

## Zero known-red, risk-based repeats
- Fix failed gates; no tolerated red/retry-to-pass. Diagnostic reruns allowed; record failures/cause. Timing/concurrency/lifecycle/prior flaky: 20/20. Deterministic: one clean pass per assigned gate unless risk warrants more. Honor assigned repeats; record counts/reasons in commit.
- Timing flake → virtual clock/events; product race → product fix; bad assertion → rewrite. No sleeps/automatic retries to mask failures.
- Failing-first: intended assertion red on original defect (targeted product fault only if needed), then green with identical tests. Setup failure/panic isn't red.

## What cloud cannot prove
Cloud: shared 4 vCPU, lavapipe Vulkan, no GPU/render node, KVM or real display. Software results don't prove physical-GPU gains. [Owner acceptance checks](hardware-test.md#owner-acceptance-checks).
