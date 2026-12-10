# Test policy

## Shape
- Behaviour is tested by journey cases: real interactions end to end (input → visible result) on the Rust harness `libs/support/journey` (tier 1: private compositor, private buses, virtual clock) and `libs/support/journey-boot` (tier 2: a real session). [Commands](journey.md#agent-quick-reference). Unit tests exist only where no interaction reaches the path: hostile or malformed input, overflow, limits, races, error paths. They test edge cases, not restated current behavior; no synthetic checks of layout or constants.
- Every test names its risk. A journey case sets `Meta.risk`, at least four words, the failure the case catches. A `#[test]` fn name states a behaviour in two words or more, never `works`. Why: a test with no named failure cannot be judged, kept or deleted. Check: `check-guards` (risk), `check-quality` (`vague-test-name`).
- Time is virtual. Cases wait on `until`/`until_frame` (events), never on real time or timeout-driven frames; the virtual clock exists only with the `test-switches` feature. Why: sleeping tests are slow and flaky. Check: `check-vclock`.
- Each test isolates itself: private sandbox, sockets, buses and directories, no real display, input, network or Nix, no use of the live desktop. Unexpected warnings or errors fail the case.

## Nothing stored
No image, frame dump, `.trace`, profile bundle, zip or plan document in git. Frames are written on demand by `journey.shot(name)` to `<target>/journey-shots/<case>/`; numbers and findings go in commit bodies; plans and decisions live in `.agents/`. Allowed: decoder test inputs and the demo wallpaper, named with reasons in `check-guards`. Why: stored evidence rots, bloats history and is judged by eye. Visual changes are inspected from a fresh shot, not a stored reference.

## Zero known-red, 20/20
- There is no tolerated-red list and no retry. A failed case fails the gate; it is fixed, not re-run. Why: a case that may fail proves nothing.
- Every case passes 20 of 20 runs (the refactor's acceptance bar; new cases report their x20 result in the commit body).
- A flaky case is classified, then fixed at its cause. Timing: move to the virtual clock or an event channel. Product race: fix the product. Bad assertion: rewrite it. Never add sleeps or retries.
- Failing-first: for a behavior change, plant the product fault by hand; only the intended assertion failure counts, not a setup failure or panic.

## What cloud cannot prove
The cloud has no GPU or render node, no KVM, no real display and a 4 vCPU shared host; Vulkan is lavapipe. Software-rendered results do not prove physical-GPU gains. Owner hardware checks are listed in [hardware](hardware-test.md#owner-checks-after-the-2026-12-refactor) and [migration](../migration-2026-12.md#d-owner-hardware-checks).
