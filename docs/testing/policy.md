# Test policy

## Shape
- Journeys test real input → visible result: Rust `libs/support/journey` (tier 1: private compositor/buses, virtual clock), `libs/support/journey-boot` (tier 2: real session). [Commands](journey.md#agent-quick-reference). Unit tests only for unreachable interaction paths: hostile/malformed input, overflow, limits, races, errors. No synthetic layout/constant assertions or restating current behavior.
- Name the failure caught: journey `Meta.risk` ≥4 words; `#[test]` name ≥2 words describing behavior, never `works`. Unnamed risks can't be judged/kept/deleted. Checks: `check-guards` (risk), `check-quality` (`vague-test-name`).
- Virtual time; wait on events via `until`/`until_frame`, never real time/timeout-driven frames. Clock only with `test-switches`. Avoid slow/flaky sleeps; `check-vclock`.
- Private sandbox, sockets, buses, dirs; no real display/input, network, Nix or live desktop. Unexpected warnings/errors fail.

## Nothing stored
No images, frame dumps, `.trace`, profile bundles, zips or plans in git. Fresh shots via `journey.shot(name)` in `<target>/journey-shots/<case>/`; numbers/findings in commit bodies, scratch plans `.target/`. Exceptions: decoder inputs/demo wallpaper, named with reasons in `check-guards`. Stored evidence rots/bloats; inspect fresh shots, not stored references.

## Zero known-red, 20/20
- No tolerated red/retry: fix failed gate. Every case passes 20/20; new cases record x20 in commit.
- Classify flaky cause: timing → virtual clock/events; product race → product fix; bad assertion → rewrite. No sleeps/retries.
- Failing-first behavior changes: plant product fault; only intended assertion failure counts, not setup failure/panic.

## What cloud cannot prove
Cloud: no GPU/render node, KVM or real display; shared 4 vCPU, lavapipe Vulkan. Software rendering proves no physical-GPU gain. [Owner acceptance checks](hardware-test.md#owner-acceptance-checks).
