# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `main` (owner 2026-12-09: lead works on main; claude/eager-feynman-knyy4x fast-forwarded into main at bcc4af5, now retired). Owner test build `443f6ae`; owner profiles from `ca61169`; draft plan 1161580. Since then merged: docs plan C/D, Phase 2 1f48ae8, I3 80faa6c, tray wraps at 6 items, B1 (c843976), A2 split 644b4df (72c58b9).
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need).

## Owner requests (open)
- OWNER 04:0x: SC1 polled with sleep (stop guard refused idle; ~575k ctx/poll). Fixed 746f4d9: .target/worker/waiting PID lets worker idle. SC1 interrupted + told to pull hook.
- Provenance tags banned in docs; check-docs enforces (bb3dfb2).
- OWNER 03:27: start no more workers (PF4 was last); finish existing sessions. Security reviews (K3 keyring) → lead reviews itself unless owner allows a reviewer.
- OWNER 03:49: degraded worker (misreads directives, repeats defects, long context) → archive + fresh session with compact brief (lead.md#watchdog).
- OWNER 03:2x profiler focus: PF3 (6a5d246) + PF4 (7cc6126) + CI1 (4f6bcd4) MERGED 04:1x (gates10 lint/docs/tests/profile-gpu/hdr-switch/windows/panel-dock ok; lint ok on main). Archived. PF4 report never sent (no send tool). X2 54c16fa clean loops running.  04:2x OWNER: merge last sessions. X2 54c16fa gating int11 (logs11). SC1 ad7801db told: hand off partial ([~] unmigrated surfaces). K3 4de8213: local security-review agent running; then owner shot approval.  OWNER 04:3x approved K3 keyring card design (shots/k3/polkit).  X2 MERGED 828bc8f, archived. K3 review (local agent): crypto ok; MED-1 caller spoof (exe basename/race) + LOW NameOwnerChanged sender, denial cache, session cap, zeroize → sent back to K3 04:3x.  OWNER 04:4x allowed SC2: session_018eWcZ7PKzAHx38yGRP64sg → claude/feat-sc2-scroll-migrate (base SC1 ad7801db; panel/menus/dropdown/pickers/portal/image_view; rebase after SC1 merges).
- Unified smooth scroll module w/ acceleration, all apps (owner 02:55): SC1 session_018eWcZ72NeVdJweh9gXiNMh → claude/feat-sc1-smooth-scroll (base 4dbba14).
- Docs/context plan (approved 2026-12-08). Done: A, B (quiet `scripts/dev/run`, cargo guard), C, D. E done. Plan text: first commit of this file.
- Phase 1 perf before/after numbers in final report; final validation and reprofile.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents. Cloud only; Paseo dropped.
- Worker model = exact latest ID: Sonnet (`claude-sonnet-5-5`) when the lead runs on Anthropic, latest Sol when it runs on OpenAI Codex; effort medium.
- Non-overlapping phases may run concurrently; wait when paths overlap. Workers never idle.
- No perf judgement or revert of A2 until more data (owner, 22:45).
- Agents compile only what their session needs; no environment prebuild (owner, 22:50).
- Tray: two columns when tray items + status indicators exceed five (owner, 96f80b4).
- Plan requests: plan mode, two passes (draft + depth/edge cases), wait for owner confirmation (owner, 2026-12-08; lead.md#owner).
- Owner reads only the lead; workers/subagents write token-minimal for agents (owner, 2026-12-08; AGENTS.md).
- Subagents never run on the lead model: `model: sonnet` (owner, 2026-12-08).
- B-HDR: SDR content in HDR must match SDR mode 1:1 (owner: "not broken like Windows"); reference-white auto (config > EDID FALL 203-400 > 300); fix MaxCLL/MaxFALL; browsers keep protocol sRGB tag. Gamma 2.2 is already the default. Video thumbnails use ffmpegthumbnailer only if installed (owner, 2026-12-08).

- Tests: journey flows for behavior; unit tests only for what interactions cannot reach, edge cases only; synthetic tests removed repo-wide (X1); visuals via shots (owner 2026-12-09; verification.md).
- Lead merge → PostToolUse hook `scripts/hooks/lead-merge-check.py` lists unstarted work; dispatch what is unblocked (owner, hook not instruction).
- Profiler-based perf work ends with a post-handoff profiler improvement report; lead triages into a profiler worker (owner 2026-12-09; profiling.md#improvement-report).

## Owner requests (2026-12-08)
- Approved plan `.agents/plan-2026-12-08.md` (99ab73a): HDR SDR 1:1, Files MIME icons + footer, elevated delete via polkit, video thumbnails, wm crash, profile perf (uploads, damage, pacing, idle, ring).
- Owner pushed dc7b698 "Fix permissions" (session-tool allow rules). Workers always get explicit `permission_mode: auto` (lead.md#dispatch).
- New feature (23:33): notifications auto-dismiss by urgency (mako-like), animations, clean stacking → N1.

## Owner crash 01:16 (2026-12-09, build 2323e00): wm crash loop, profiler.json ring_bytes on K1 offload thread hit control-thread assert. Lead hotfix f978d6a (test-crates wm + lint ok; no failing-first test possible). Owner to retest main.
## Owner requests 00:20: C1 auto crash zip, H2 CLI HDR/SDR toggle (dispatched).

## Merged 2026-12-09: R1 ea81ab6→47134d1 (lint ok; HDR path unexercised by journeys; session archived)

## Merged 23:58 (squash, lead branch; combined test-crates 17 crates PASS at 106a268; lint ok except known attribution; sessions archived)
- F2 bd2f2b1→12bd62c, F3 762e429→688d747, F1 53aa1cc→78155f2 (behavior-files conflict: kept both), H1 3487c49→3ef78c7, K1 2e0e940→690db56, R2 7b3d6b1→ef36f4b, R3 c16fa53→5253a33 (R3 may push a final update; told to skip ring replay unless cheap).
- Review notes: F2 remove_elevated has a parent-component swap race (low; needs attacker-owned ancestor); verified_tool accepts root-owned sticky dirs. F3 decoders get absolute paths (confirm in A1). Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3 numbers.

## Merged 00:3x (combined test-crates 13 crates + lint PASS at 8d33734 after D1/M1 tests fix): S3a 3800d23→bc56576, S2b ccbddc8→21a57ac, S2a bf7ecb7→7444f57, S1a 8a8ec33→99dc725, D1 0623386, M1 bf1a675 (shot.py/python-format-files conflict: kept both). S1a S2a S2b S3a O2 archived.
- Open: LGN-01 unfixed (with WM-04 reply tracking); WMH-08 inhibitor escape key = owner choice; PRT-02 List/Manage left ungated (lead: keep, settings tools use them); WMH-01/WM-08/CAP-01/02/WMH-04 no regression tests (no in-process Wayland harness); DBS-01 rejects ay >2 MiB; S1a windows-journey "dump" failure = profiler panic, fixed f978d6a.
- O2: no regression; context mode hides active outline on mouse focus / single window by design. Owner asked: try focus-indicator=always, focus method, config.

## Workers (Sonnet, medium, auto)
- Merged 02:4x to main (squash stack int2, base 1ea1bfb → 991cc98, then 2554fa3): L1, LG1 (LGN-01 partial: TakeDevice/ReleaseDevice still sync), O3, P1, H3 (wants owner HDR numbers re 400-nit EDID default), N1, X1 (O3 tests dropped per rule). Gates: lint ok, test-crates 9 crates ok, journeys hdr-switch/notifications/notification-expiry/profile-gpu/files-ops/portal ok; windows = W1; panel-dock AppImage artwork flake 1/3 (also without S3b); lock fails on main too. greeter-login vulkan check pending (N1 saw a failure). Sessions archived. X1 follow-up pass sent.
- Security batch MERGED 03c60f3 (S1b 8679050, S3b 65dfbc7 [partial #2 accepted], NU1 3858bed; SR1/4/5/6 reviewed). files-ops fails on 52d183d too (bisect logs9) = pre-existing flake. Archived.
- C1 merged 9f72024→98ae480 + lead fix e168fd9 (script aborted under set -e on journal/free/vram; test /tmp+TMPDIR). Unverified: nix build, real systemd-run, notify-send. Archive C1.
- Merged+archived: RC1 ba61864, T1 39421a4 (low contrast over dark noted), H2 afe7087 (KMS modeset untested on HW), S4, D1/M1.
- K3 session_018eWcZ9KBFGFfQEDkja2rMa → claude/fix-k3-keyring-vpn (owner: GTK "Unlock Login Keyring" after greeter login, should unlock via PAM + Stilra-styled prompter; last VPN not remembered/autoconnected) OWNER 02:2x: build Stilra keyring prompter (SystemPrompter), sent; VPN done on branch e8e108d. After K3 reports: spawn independent security/bug review worker on the keyring prompter (owner). 02:48 owner: allow RustCrypto exception (aes cbc crypto-bigint hkdf sha2 zeroize, pinned); shots k3 for approval; then keyring security review.
- F4 ARCHIVED 03:49 (degraded: ignored owner dropdown directive). F5 session_018eWcZ8K5GsqP46yzcjKdKL → claude/feat-f5-compress-dropdown DONE fd84923 (gates lint/docs/files tests/files-compress ok); storyboard sent to owner 04:2x. OWNER 04:2x: "Dropdown should match the size of the button. Fix such inconsistencies" → F5 fixed 1136a36 (one Dropdown for trigger+list, SUFFIX 96; audit: no other mismatches; journey trace assert). OWNER 04:3x APPROVED. Squash 604639e on main (unit test dropped; pushed pre-gates for stop hook); gates pending after panel-dashboard baseline run: lint, test-crates -p files -p files-ops -p stilra-ui, journey files-compress sw+vk. Then archive F5.
- SC1 DONE bad4503 (files+seek on Scroller); panel-dashboard fails both renderers; lead checking main baseline 04:2x, then merge SC1; SC2 rebases after.

## WM perf plan (owner approved 2026-12-09, `.agents/plan-wm-perf-2026-12-09.md`)
- WP1 merged a99a563 (worker had cloud nix 403; lead ran gates in a shared clone, nix can't read worktrees: lint/test-crates wm/hdr-switch/panel-dock ok, windows = W1). Real KMS timing unverified. Archive WP1. L1 session_018eWcZA7vs3rgL6FAcSrtQs → claude/chore-l1-split-files (main fails check-docs line limit: dispatch/draw from WP1, fake_clock/timeline from PF1; lead missed it behind the attribution lint error). PF1 merged 19fc9cb (bench-frame-profile --pacing 3 sw+vk, test-crates wm, panel-dock, hdr-switch ok). Cloud workers lacked nix: briefs must say run `scripts/dev/cloud-nix-prep` on 403. WP4 session_018eWcZ7j9LvT6CUnbVY3ZW4 → claude/perf-wp4-profiler-overhead (base 6ba8adb; item 2 dropped, WP1 needs fence; P1 is python-only, no overlap). WP2 uploads (+WM-16) and WP3 commit coalescing after S1b. Merge order WP4, WP1, WP2, WP3; then owner reprofile + before/after table.

## Dispatched 02:01 (owner: start all remaining; base 5a23b41; each told to avoid open-branch hunks and rebase after S1b/N1)
- 03:0x MERGED LW1 (d4abe0a) + W1 (c310a74) after SR1/SR2; gates tests/portal/profile-gpu ok, windows 1/2 (x11_activation flake), panel-dock flake; LW1/W1/SR2 archived. 1559c0b on main carries attribution (shared clone lacked commit-msg hook; now installed in v3). X2 session_018eWcZAdqSsMMNHxw2Ay5ED → claude/fix-x2-x11-activation-flake.
- WP2 session_018eWcZ7H1igk4RRigET2usE → claude/perf-wp2-uploads (+WM-16, SYS-03) DONE 63aa964 (native-scaled lazy [~] not done; no numbers). Profiler report: lazy-gate per app, upload bytes/pool hit, post-viewport damage, journey repeat-N variance, WM-16 marker → PF2 session_018eWcZ8A81xtbyUgJKwPdPM claude/perf-pf2-profiler (builds on WP4+WP2 branches; 8 items). MERGED 03:0x with WP4 (674b366, 44424fc, fmt 1559c0b); gates lint/docs/tests/profile-gpu/hdr-switch/panel-dock/notifications/portal ok, windows = W1; greeter-login ok on main+pre-merge (N1 report not reproduced). WP2/WP4/SR1 archived. Left: WP2 wallpaper lazy, before/after numbers (owner reprofile).
- WP3 MERGED 231efb0 (gates ok incl windows; lead wrapped long line). Archived. PF3 session_018eWcZAgbPQijT6bApwpwNy → claude/perf-pf3-profiler (base PF2 ef4f6e7; owner 03:10). SY1 gating int6.
- SY1 MERGED 0eab24b (SR3 + lead review; gates lint/docs/tests/portal/profile-gpu/hdr-switch/windows ok). Archived. CI1 session_018eWcZ6apWquKffWV2DY2Hk → claude/fix-ci1-cloud-vendor (cloud just test-crates: no wayland-client in vendor).
- WP4 also owns: profiler control-thread dump regression test; WM-05. WP4 DONE c01523e (sampler −24%, dump loop 4.95→1.97 ms; client rows lose PSS breakdown; backdrop reset untested).
- Not startable: R1 follow-ups (need owner trace); P1 merged.

## Known failures
- panel-dock "dock did not show all three gap frames" failed once, passed on rerun (load flake).
- Attribution: old lead commits are now in main history, so the check (base..HEAD vs main) passes. Hook installed; never add attribution trailers.

## Next actions
1. Watchdog every 10 min; review/squash-merge workers into main as they finish. A1 audit done (a615fcc): dispatch fix workers next.
3. After merges: owner test build, HDR A/B, reprofile, before/after table (covers A2 gaps).
