# Test policy

## Shape
- Journeys: real input → visible result. Rust `libs/support/journey` (tier 1: private compositor/buses, virtual clock), `libs/support/journey-boot` (tier 2: real session). [Commands](journey.md#agent-quick-reference). Unit tests only for paths interactions can't reach: hostile/malformed input, overflow, limits, races, errors. No synthetic layout/constant assertions or restated current behavior.
- Name the failure: journey `Meta.risk` ≥4 words; `#[test]` name ≥2 words describing behavior, never `works`. Unnamed risks can't be judged/kept/deleted. Checks: `check-guards` (risk), `check-quality` (`vague-test-name`).
- Virtual time; wait on events via `until`/`until_frame`, never real time/timeout-driven frames. Clock only with `test-switches`; no slow/flaky sleeps (`check-vclock`).
- Private sandbox/sockets/buses/dirs; no real display/input, network, Nix, live desktop. Unexpected warnings/errors fail.

## Nothing stored
No images, frame dumps, `.trace`, profile bundles, zips or plans in git. Fresh shots: `journey.shot(name)` → `<target>/journey-shots/<case>/`; numbers/findings in commit bodies, scratch plans `.target/`. Exceptions: decoder inputs/demo wallpaper, named with reasons in `check-guards`. Stored evidence rots/bloats; inspect fresh shots, not stored references.

## Zero known-red, risk-based repeats
- Fix failed gates; no tolerated red or retry-to-pass. Diagnostic reruns are allowed; record failures and cause. Require 20/20 for timing, concurrency, lifecycle or prior flaky cases. Deterministic cases: one clean pass per assigned gate unless risk warrants more. Honor assigned repeat counts; report counts/reasons in commit.
- Classify flaky cause: timing → virtual clock/events; product race → product fix; bad assertion → rewrite. No sleeps or automatic retries to mask failure.
- Failing-first: intended assertion must fail on original defect or targeted planted product fault, then pass with identical tests. No extra fault if original is red. Setup failure/panic does not count.

## What cloud cannot prove
Cloud: no GPU/render node, KVM or real display; shared 4 vCPU, lavapipe Vulkan. Software rendering proves no physical-GPU gain. [Owner acceptance checks](hardware-test.md#owner-acceptance-checks).
