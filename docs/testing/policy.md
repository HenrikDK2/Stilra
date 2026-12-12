# Test policy

## Shape
- Journeys: real input → visible result ([tiers and commands](journey.md#agent-quick-reference)). Unit tests only for paths interactions can't reach: hostile/malformed input, overflow, limits, races, errors. No synthetic layout/constant assertions or restated current behavior.
- Name the failure: journey `Meta.risk` ≥4 words; `#[test]` name ≥2 words describing behavior, never `works`. Unnamed risks can't be judged/kept/deleted. Checks: `check-guards` (risk), `check-quality` (`vague-test-name`).
- Virtual time; wait on events (`until`, `until_frame`), never real time or timeout-driven frames. Clock requires `test-switches`; no slow/flaky sleeps (`check-vclock`).
- Private sandbox/sockets/buses/dirs; no real display/input, network, Nix, live desktop. Unexpected warnings/errors fail.

## Nothing stored
No images, frame dumps, `.trace`, profile bundles, zips or plans in git. Fresh shots: `journey.shot(name)` → `<target>/journey-shots/<case>/`; numbers/findings in commit bodies, scratch plans `.target/`. Exceptions: decoder inputs/demo wallpaper, named with reasons in `check-guards`. Stored evidence rots/bloats; inspect fresh shots, not stored references.

## Handling failures
- Run each assigned check once by default; fix failures and verify. Record diagnostic reruns and cause. Never rerun until green to dismiss failures; no automatic retries or tolerated-red list.
- Classify flaky cause: timing → virtual clock/events; product race → product fix; bad assertion → rewrite. No sleeps to mask failure.
- Failing-first: intended assertion must fail on original defect or targeted planted product fault, then pass with identical tests. No extra fault if original is red. Setup failure/panic does not count.

## What cloud cannot prove
Cloud: no GPU/render node, KVM or real display; shared 4 vCPU, lavapipe Vulkan. Software rendering proves no physical-GPU gain. [Owner acceptance checks](hardware-test.md#owner-acceptance-checks).
