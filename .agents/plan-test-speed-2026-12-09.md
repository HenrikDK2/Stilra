# Plan: faster path from "worker done" to "merged" (2026-12-09)

Owner request 23:10Z: beyond journey speed (JS/JS2), what else slows new implementations; plan and delegate.

## Evidence (lead session, 4 cores, no GPU)
- Full merge gate journey step: 1901 s (HT squash, 22:19-22:51Z). One lead worktree, one merge at a time.
- 23:09Z: five finished branches (NT, FS, AR T, HT, LK) wait behind one gate.
- Main is red on lock, terminal, vk panel-dashboard, hdr-banner: the full gate cannot pass; the lead triages by hand, then re-runs with `--skip journey`.
- A 23-line journey-harness fix (FS) gets the same full run as a compositor change.
- Load flakes under 4 parallel journeys (handoff Known failures) cost reruns.
- Worker cold start (clone to first green targeted gate): not measured.

## Items
| ID | Change | Owner | Paths | Done when |
| --- | --- | --- | --- | --- |
| MG1 | Known-red list: merge gate passes when every failure is listed base-red (with SHA + reason + expiry), prints the rest | MG | `scripts/dev/merge`, new `scripts/dev/known-red.toml` | gate on a squash with only listed failures commits; an unlisted failure blocks; stale entry (journey green) is reported |
| MG2 | Batch merge: `merge A B C` squashes each as its own commit, gates the stack once, on failure bisects to the offending branch and merges the rest | MG | `scripts/dev/merge` | 3 branches, 1 gate run; a planted failing branch is isolated, the other two land |
| MG3 | Gate in a scratch worktree so the lead tree stays clean and handoff commits never race the staged squash | MG | `scripts/dev/merge` | lead worktree clean during a gate; Stop hook quiet |
| JS3 | Journey selection from changed paths (path -> journeys map, full run for shared/compositor paths, `--all` override), used by `gate --changed` and merge | JS (after JS2) | `scripts/journey/`, justfile | harness-only diff runs only its journeys; wm diff runs all; map lint fails on an unmapped path |
| BR | Base-red to zero: lock (LK, DL at P3R), hdr-banner (HT4), panel-dashboard (OC2), terminal (TR, new) | LK, P3R, HT, OC, TR | per worker | `known-red.toml` empty |
| BC | Measure worker cold start from real sessions (clone, nix, cargo build, first journey); propose cache (setup-script prebuild, shared target/sccache, nix store) with measured saving; plan only | BC | `.agents/plan-build-cache-2026-12-09.md` | numbers per phase for >= 5 sessions; ranked proposals; owner items flagged |
| ENV | More cores for the cloud environment (flakes + wall time) | owner | environment settings | owner decision after BC numbers |

## Order
MG1 first (unblocks today's queue), MG3, MG2. TR and BC in parallel now. JS3 queued behind JS2. ENV after BC.

## Not planned
- Skipping the lead re-run of gates: independent acceptance stays (verification.md).
- Widening tolerances or disabling flaky journeys.
