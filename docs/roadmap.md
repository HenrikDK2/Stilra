# Stilra audit roadmap

**Historical audit · snapshot `571ac43d5` · discovery stopped during the first review**

The first snapshot covered 2,620 of 5,153 tracked entries. The second reached 2,788. At the requested stopping point, the audit had reviewed 2,869 entries, including 1,118 library entries, 952 package entries and 799 infrastructure entries. Another 117 were partially traced and 2,167 were mapped only. Measurement work crosses those boundaries. A reviewed file may still contain defects.

## Contents

- [Current status](#current-status)
- [Verification issues after the audit](#verification-issues-after-the-audit)
  - [VERIFY-01 · Bubblewrap UID mapping](#verify-01-bubblewrap-uid-mapping)
  - [VERIFY-02 · Bash on the Nix PATH](#verify-02-bash-on-the-nix-path)
- [Screenshot reports](#screenshot-reports)
- [Findings at the stopping point](#findings-at-the-stopping-point)
- [Second snapshot](#second-snapshot)
- [Priorities](#priorities)
- [Shared search](#shared-search-criteria)
- [HDR and verification limits](#hdr-and-verification-limits)
- [Reading the findings](#reading-the-findings)
- [Libraries and shared services](#libraries-and-shared-services)
- [Applications and compositor](#applications-and-compositor)
- [Infrastructure and checks](#infrastructure-and-checks)
- [Measurements and journeys](#measurements-and-journeys)

## Current status

At `5d3d85dfe` the branch retains all **651 entries** reconciled at `db55da06d`. The [historical register](#reading-the-findings) had 651 review IDs. Counting two additional evidence labels and two verification blockers, then removing four retired entries, gives the same total for a different set of findings. The original observations and proposed checks remain below.

- The earlier 647-entry inventory omitted six IDs. `d280e9cde` added [Vulkan recovery tests](../libs/platform/sys-vulkan/src/vk/output_stage/tests/recovery.rs) for L7-capture (abandoned capture), L8a (cached light), L8b (missing ICC texture) and L8c (scanout format mismatch). Record device and modifier skips separately. `acc840b0e` added [empty rectangle checks](../libs/toolkit/ui-core/paint/src/rect.rs) for L58a and [tall cell reveal checks](../libs/toolkit/ui-core/src/grid.rs) for L58b.
- `b32246fc1` retired HARNESS-01, H2a, H2b and H28-01 with the integrations removed in `274e3bd74`. Only HARNESS-01 and H28-01 had entries in the 647-entry inventory.
- [Shared search](#shared-search-criteria) has worker and keyboard measurements at `45d283b99`. [P122](#task-manager) remains disproved by the fixture.
- [Runner checks](#verification-issues-after-the-audit) and [journey timings](#launcher) have local evidence. [Physical HDR checks](#hdr-and-verification-limits) still require measured light and monitor behavior.
- **Open software work** includes the M50-02 race between the last length check and truncation, L170 bidirectional display and selection, reproduction of the [two screenshot reports](#screenshot-reports) and full gate verification on the integrated revision. The original discovery stopped with 117 partially traced and 2,167 mapped-only entries.

### Integration checkpoints

The 14 work groups assign 649 current IDs exactly once. VERIFY-01 and VERIFY-02 account for the other two. Counts exclude the four retirements above. The commits identify integrated changes. Each finding retains its original observation and verification criteria, including work that still needs a reproducer or hardware.

| Group | IDs | Scope and branch commits |
| --- | ---: | --- |
| 1A | 50 | Development checks and launcher `fc595ae17`, `d635cb2b0`, `96ca75032` |
| 1B | 39 | Devtools and benchmarks `b5803209c`, `68bc0fd57`, `24125fcee`, `2f66f28ca` |
| 1C | 44 | Files `01cf7a709`, `448ca8a5c`, `ce896c25e`, `395f0ea57` |
| 1D | 58 | Panel `45ca1430e`, `80653483f`, `005a4b6e0` |
| 2A | 59 | Rendering and display `01d028daf`, `5b0557a94`, `5d3d85dfe` |
| 2B | 64 | Profiles, capture and HDR white `575dc8d9b`, `e4d879745` |
| 2C | 32 | Flow client, input and frame feedback `d1de02abd`, `5c61dccd1`, `47591e992`, `9c87e3757`, `1a94013c8`, `950fc5571` |
| 2D | 48 | Vulkan, dma-buf and color `d280e9cde`, `811e41ce8`, `cdeb62c64`, `31aa3b8ae` |
| 3A | 49 | Images, icons and text `d91d65898`, `4f6673607`, `5e46f7786` |
| 3B | 41 | UI, application surfaces and lock `acc840b0e`, `d5ea2bbe1`, `61a321c99` |
| 3C | 58 | Support, traces and tests `5bcf457b9`, `a135ad7df`, `c9af24c0d` |
| 3D | 13 | Search and platform services `de3f84273`, `069e9addc`, `3d2f6beeb`, `45d283b99` |
| 4A | 50 | Applications, screenshots and wallpaper `76dd71d1f`, `926cfecc9`, `6fa75e8e6` |
| 4B | 44 | CI, Nix and tooling `8da1ffd43`, `7162a07b6`, `442498983` |

Group 2C also covers production window and pointer behavior. `b97cddcfb` preserves window images on focus, scale and retile changes and carries fractional motion across outputs. `38cb15a61` checks blocked-edge allocations on two and ten outputs. `31aa3b8ae` extends edge repetition to cropped and video samples. M01-04 in `24125fcee` requires confirmed captures and reaps portal consumers on reporting failure.

**Earlier exceptions.** The 647-entry inventory recorded 358 open items, 267 fixes, 14 transfers, three suspected false positives, three prior fixes and two host checks. Those labels predate integration. The transferred work now has these checkpoints.

- COLOR-02, KMS-02 and L76 span plane selection, peak clipping and fence recovery in `5b0557a94`. COLOR-03 shares shader flags and documents stepped samples (`01d028daf`, `cdeb62c64`). L47 propagates YUV decode failure in `01d028daf`. H34-02 separates mapping from presentation feedback in `950fc5571`. Physical output remains unmeasured.
- FIXTURE-01 exercises all seven wallpaper JPEGs in `4ad3ecd0d`. L179 and L180 share icon sizes and retry theme candidates in `ce896c25e`. H8-02 checks cache profiles in `b6a16b152`. L170 covers ellipsis in `5e46f7786` with the direction limit above.
- L85 retains the [system services feature](../libs/facade/app/Cargo.toml) and public reexport for downstream callers. L138 shares device decoding in `3d2f6beeb`. P129 distinguishes same-name sessions by ID in `76dd71d1f`.
- L100 uses a suspend-aware timer and a monotonic profiling timestamp. P70 has separate worker completion and window icon update paths. That alone cannot establish duplicate invalidation. P84 shares invisible-character and length checks across typing and pasting. Final validation also trims whitespace. P62 exercises a minute change during a press, HDR-01 runs in the combined Vulkan test binary, and the third prior fix was retired with HARNESS-01.

## Verification issues after the audit

The original failures below are separate from the historical audit. Local sandboxed tests and session journeys now start successfully. `f58b5c90d` mounts Bash read-only and `442498983` restores the cache test’s private PATH. Six complete journey runs at `6a47d983c` establish that this runner reached the tests. This leaves verification of the full gate on the integrated revision pending.

**Historical failures.** On `654a14f65`, `just pre-review` failed after 354.2 seconds. Lint and shipped builds passed. The full test and session journey stages failed before they could establish coverage. Both errors also appeared on `571ac43d5`. The failed gate stopped this pre-review run before the devtools tests, package-source check and slow-test measurements (`tools/devtools/pre-review:45–55,76–85`).

The local gate summaries were `target/run-logs/1798284533228-259947.log` on `654a14f65` and `target/run-logs/1798276103779-59600.log` on `571ac43d5`. Each checkout recorded the errors in `.target/logs/failed-gate/gate-summary.log`. Save that directory before another failed gate replaces it. Source locations below refer to `654a14f65`.

### VERIFY-01 Bubblewrap UID mapping

The tests stage exited 1. Bubblewrap reported `bwrap: setting up uid map: Read-only file system` when starting the sandbox. The compositor prebuild failed before the workspace nextest run. Doctests also failed at sandbox startup. The logs do not establish which host setting prevented mapping.

- **Evidence** · `.target/logs/failed-gate/gate-tests.log`, `test-crates-journey-wm.log` and `test-crates-doc.log` in the same directory.
- **Source** · `tools/launch/src/sandbox.rs:182–216,239–241`, `tools/dev/src/ops/test_crates.rs:197–207,307–333`, `tools/dev/src/ops/test_crates/journey.rs:40–45`.
- **Resolution and verification** · Provide a runner that supports the [isolated test harness](development/testing.md#harness) and user namespace UID mapping. Keep Bubblewrap and its isolation flags enabled. Run `tools/scripts/dev/sandbox true`, then `just test-crates --no-cache --doc`. Confirm that the compositor builds, nextest runs the expected suites and doctests pass.

### VERIFY-02 Bash on the Nix PATH

The session journey stage exited 2 with `journey-boot: bash not on the Nix PATH`. The host setup searches only PATH entries under `/nix/store/`. It found no Bash there, so the real desktop session cases did not start.

- **Evidence** · `.target/logs/failed-gate/gate-journey.log`.
- **Source** · `.justfile:179–184`, `libs/support/journey-boot/src/host.rs:40–58,73–81`.
- **Resolution and verification** · Start the [project Nix development shell](development/launchers.md#nix-preparation) on the runner. Verify that Bash and `env` resolve through Nix store PATH entries and that the shell supplies `WM_APPS_MESA`. Keep the session sandbox and Nix path restriction. Run `just journey` and check case results and skips. Once both issues are resolved, rerun `just pre-review` and require all four gate stages and the remaining review steps to pass.

## Screenshot reports

The [numbered window fixture](../packages/stilra-screenshot/main/tests/window/mod.rs) from `76dd71d1f` checks Escape delivery across focus restoration, Region export, Window preview samples and every saved Window pixel. Its parent test `capture_editor` passed in all six timed runs at `6a47d983c`. Neither original report has a confirmed cause. Reproduce the affected application, popup state and GPU format separately.

**SCREENSHOT-01** · Escape also affects the underlying application

Dismissing the screenshot editor with Escape appears to affect the application beneath it. The current ordinary keyboard route rejects an unmatched release. Opening an exclusive overlay can dismiss a grabbed popup before Escape is pressed. A visible change alone cannot distinguish focus changes, popup dismissal and duplicate key delivery.

- **Source** · `packages/stilra-screenshot/editor/src/input/actions.rs:43–70`, `packages/stilra-wm/main/src/state/arrange.rs:16–28`, `packages/stilra-wm/input/src/keyboard.rs:174–199`, `packages/stilra-wm/input/src/route.rs:54–79`
- **Verification** · Log focus, popup dismissal and key events in a separate application. Wait for editor focus, press Escape, hold through exit and release after focus returns. Neither edge should reach the underlying client. Compare a quick tap, a focus-only transition and a second deliberate press after dismissal on Wayland and Xwayland.

**SCREENSHOT-02** · T3 Code appears black in Window selection mode

On a build from before the HDR corrections, selecting the T3 Code window produced black content in both the screenshot tool and the saved image. The exact revision is unknown. This is a separate capture report from the brightness changes during interaction. The selected preview and export share a single window capture. A deferred or failed GPU readback could leave a black placeholder that passes the current readiness check. Ordinarily a successful readback start marks the image as restoring, so delivery waits. The conditional placeholder path appears in both comparison revisions. The actual buffer type, source content and timing are unknown. Region and full-output modes can instead use an output snapshot. Window capture follows a different path from the display mirror in KMS-02.

- **Source** · `packages/stilra-screenshot/editor/src/capture.rs:91–124`, `packages/stilra-screenshot/editor/src/export/job.rs:27–45`, `packages/stilra-wm/main/src/capture/window/direct.rs:191–206`, `packages/stilra-wm/main/src/capture/window.rs:66–71`, `packages/stilra-wm/main/src/commit/dmabuf/lease.rs:20–62`
- **Verification** · Compare 6250e6a76 and 571ac43d5 with a numbered color grid in Window and Region. Check first CPU frame, selected preview and saved pixels for SHM and GPU 8/10-bit and FP16. Delay and fail readback, verify successful import as control, track placeholder and SDR shadow freshness.

## Priorities

1. **Protect user data and running sessions.** Reproduce clipboard loss on failed Cut (L93), stale rename and drop targets (L119, L120), cleanup across linked directories (H4-01), stale backup restoration (H21-01) and the dashboard crash (P31). Use disposable directories for destructive cases. A failed operation must preserve the original data and leave a recoverable state.
2. **Make failing checks visible.** Start with zero-test filters (P69), swallowed renderer errors (HDR-03, L3), incomplete cached suites (H8-03), missing worker results (H16-02) and skipped hardware workloads (H34-01). A deliberately broken case should fail and identify the affected test. Keep genuine capability skips visible.
3. **Verify display ownership and color.** Trace XR30 fallback after ownership release (KMS-02), pending submissions (L7) and cursor-only updates (P15). Establish whether adaptive retirement is reachable (KMS-01). Check color and damage under real display transitions before claiming parity.
4. **Define acceptance criteria for shared search.** Validate the existing Seek contract first. Exercise Files operations against each original path, including during updates.
5. **Establish comparable measurements before optimizing.** Resolve missing counter paths (H33-01), contaminated controls (H39-01) and mismatched workloads (H36-03). Compare identical inputs, compiler settings, cache state and sample counts. Separate compile, launch and steady-state costs. Keep independent fixtures where they detect different failures.
6. **If the audit resumes, finish discovery.** Revisit partially traced interfaces and then the remaining mapped files. Follow changed contracts across producers, consumers and tests. Group findings that share a cause before estimating the work.

## Shared search criteria

`de3f84273` added [shared traversal, matching and ranking](../libs/services/desktop/search/src/path_search.rs) for Seek and Files. `069e9addc` corrected Files row actions and warm cache replay. Seek owns launcher applications, recent suggestions, cache writes and result limits. Files searches recursively below the current directory and cancels superseded queries.

The [worker fixture](../packages/stilra-files/ops/src/lanes/search/tests.rs) covers native names, duplicate matches and visibility. The original small-tree Files journey left large-tree timings open.

At `45d283b99`, the [worker comparison](../packages/stilra-files/ops/tests/search_consumers.rs) ran both consumers on one private tree with 16,384 distractors and 18 visible matches. Seek indexed this tree as its synthetic home and returned eight results. Files searched it outside its own synthetic home and returned all 18. Times are medians in milliseconds from query submission over five isolated sandbox runs with development builds.

| Worker and query | First observed hit | Completion |
| --- | ---: | ---: |
| Seek, fresh | 0.917 | 17.099 |
| Seek, validated persisted index | 17.368 | 17.717 |
| Seek, in-memory repeat | 0.033 | 0.364 |
| Seek, superseding query | 0.027 | 0.367 |
| Files, fresh | 0.158 | 15.002 |
| Files, repeat | 0.056 | 13.777 |
| Files, superseding query | 0.047 | 13.060 |

Fresh workers had no saved index. The kernel cache remained intact. The first hit with Seek’s persisted index arrived later than on a fresh query. Different result limits and cache states preclude a general speed comparison.

Five [Files keyboard journeys](../packages/stilra-files/main/tests/journeys/journey_search.rs) with `JOURNEY_GPU=cpu` used a separate private tree outside home with 16,384 distractors and two duplicate matches. From the final key of the first `duplicate` query, median key dispatch took 0.050 ms (range 0.046–0.050), the first observed hit 2.917 ms (2.869–2.995) and completion 19.826 ms (17.108–19.948). These include test driver dispatch and polling where applicable. Physical input-to-display latency remains unmeasured.

A useful acceptance fixture lives outside the home directory and contains more than eight matches, duplicate basenames, hidden descendants, unreadable directories, a link cycle and filenames that cannot round-trip through Unicode. Exclude unrelated higher-ranked results from a warm launcher. Check cancellation, updates during selection, correct open and rename targets, keyboard access and worker shutdown. Measure first result, completion, warm queries and interaction latency separately.

## HDR and verification limits

**HDR-01 through HDR-04.** At `5d3d85dfe` the CI filters ran locally on Nix Lavapipe. All 73 Vulkan and 40 WM cases passed without capability skips. The [combined Vulkan binary](../libs/platform/sys-vulkan/tests/all.rs) includes the ultrawide strip. Forcing full damage made the repair check fail. A 2× ten-bit viewport matched unscaled PQ codes before, during and after a popup on both direct and copy paths. GPU work, physical plane assignments, luminance and monitor processing still need hardware evidence.

An earlier 5120×1440 software Vulkan probe placed identical native HDR ramps at x=384, 2496 and 4608. A transparent popup changed the sampled ten-bit channel at **all three positions**. The earlier compositor could switch overlapping native content to its SDR copy. The revised path preserves eligible native content and composites the foreground separately.

| Observation | Sampled codes at each position |
| --- | --- |
| Initial ramp | 320, 441, 521, 769, 320 |
| Transparent popup before correction | 378, 508, 592, 667, 378 |
| Transparent popup after correction | 320, 441, 521, 769, 320 |
| Hover in the retained strip test | 320, 441, 521, 769, 595 |

The 5120×96 WM regression strip preserves the horizontal positions and dither phase. Three interaction tests passed, including a separate single-pixel textured hover over translucent content. The Vulkan SDR strip is 5120×128. Comparing full and incremental output establishes pixel agreement. It leaves the actual extent of GPU work unmeasured.

The issue was reported at multiple positions. Repeat on the affected display with identical content, hover, popup and removal at all three positions. Compare the final PQ codes, damaged regions, hardware plane assignments, color settings and HDR metadata with measured light at unchanged patches. Hold content and viewing conditions constant when varying local dimming, dynamic tone mapping and brightness limiting. Physical luminance, driver behavior and monitor processing remain open.

A local inventory listed 5,553 tests across 278 binaries, including seven ignored tests. Listing establishes selection only. One isolated profiler corpus test ran 15 synthetic scenarios in 0.94 seconds wall time with 77,320 KiB peak resident memory, excluding compilation. This single observation establishes no performance trend. No complete workspace gate or physical display validation is claimed.

## Reading the findings

The first snapshot covered 566 review IDs through L163, P157, H39 and M44. The second snapshot added 55 findings and two screenshot reports. The last update added 28 findings through L195, P172 and M56-04, bringing the register to 651 review IDs. Two additional labels retain distinct evidence for L3 under HDR-03 and P07 under KMS-01. Aliases and related observations overlap. Counting entries would overstate independent defects.

- **Confirmed** and **Code evidence** describe observed results or source behavior. Hardware reachability and user impact may still need verification.
- **Investigate** and **Needs verification** mark hypotheses, coverage gaps or possible costs. Each check below is proposed unless an observed result is explicitly stated.
- **Disproved** retains a negative result to avoid repeating work. **Implemented** identifies code changes and lists remaining verification separately.
- **Owner approval required** marks protected work, including changes to developer checks, CI, baselines, toolchain or dependency policy. This is a scope restriction, independent of confidence. Upstream changes belong with the component owner.

Source locations refer to the snapshot. Search by ID for an individual finding. The proposed checks are intended to distinguish the suspected failure from a passing control.

## Libraries and shared services

### Color

**COLOR-01** · Confirmed

CPU scRGB conversion clips linear input at one while Vulkan preserves highlights.

- **Source** · `L1`, `libs/toolkit/color/src/lib.rs:210–220`, `libs/platform/sys-vulkan/shaders/color.glsl:65–69`
- **Verification** · Compare CPU and GPU bars at 0, 1, 4 and 12.5 with SDR controls.

**COLOR-02** · Investigate

PQ identity can pass above-peak codes through hardware planes while composition clips them.

- **Source** · `L2`, `libs/toolkit/color/src/lib.rs:132–142`, `libs/platform/sys-vulkan/shaders/color.glsl:86–96`
- **Verification** · Compare 4000-nit gray on a 1000-nit output across popup transitions and agree on a peak policy.

### Vulkan tests

**L3** · Confirmed

Optional tests can treat setup failures on supported devices as successful skips.

- **Source** · `libs/platform/sys-vulkan/src/vk/output_stage/tests.rs:28–31`, `libs/platform/sys-vulkan/tests/vk_half_float.rs:18–21`
- **Verification** · Inject pipeline failure on required Lavapipe and distinguish unsupported devices.

**L63** · Confirmed

Shared-memory tests duplicate setup and silently skip pipeline or canvas creation failures.

- **Source** · `libs/platform/sys-vulkan/tests/vk_shm_dmabuf.rs:14–33`, `libs/platform/sys-vulkan/tests/vk_shm_dmabuf.rs:107–122`
- **Verification** · Check that a supported device reports setup failures and true absence remains distinct.

**L79** · Confirmed

Using the same fill on consecutive commits hides differences at bilinear boundaries between pending readback and GPU output.

- **Source** · `libs/platform/sys-vulkan/tests/vk_commit_copy/readback.rs:256–283`, `libs/platform/sys-vulkan/src/vk/commit_copy/download.rs:157–164`
- **Verification** · Use fills 42 and 86 across an odd patch edge and compare the expected blended sample of 64.

### Vulkan ABI

**COLOR-03** · Confirmed

Shader flags are copied across tests and rendering code. The fourth matrix lane is documented as unused despite stepped sampling.

- **Source** · `L4`, `libs/platform/sys-vulkan/shaders/mod.rs:129–144`, `libs/platform/sys-vulkan/shaders/texel.glsl:1–13`
- **Verification** · Check the common flag, offsets, 128-byte layout and stepped samples.

### Vulkan

**L6** · Investigate

Dropping a detached screen after a failed wait can release resources still in use.

- **Source** · `libs/platform/sys-vulkan/src/vk/screen.rs:56–77`, `libs/platform/sys-vulkan/src/vk/submission/completion.rs:69–80`
- **Verification** · Inject a wait timeout with work pending and track ownership until completion.

**L7** · Confirmed

Recording marks HDR output and capture resources initialized before successful submission. Aborted work can leave flags or layouts stale.

- **Source** · `libs/platform/sys-vulkan/src/vk/output_encode.rs:102–114`, `libs/platform/sys-vulkan/src/vk/pq_read.rs:78–113`, `libs/platform/sys-vulkan/src/vk/readback.rs:152–164`
- **Verification** · Abort first encode and capture, then compare a small retry with a fresh full readback.

**L8a** · Confirmed

Direct rendering can accept an unsupported display overlay when an indirect frame left a light image cached.

- **Source** · `L8`, `libs/platform/sys-vulkan/src/vk/display_codes.rs:106–128`, `libs/platform/sys-vulkan/src/vk/output_stage.rs:229–232`
- **Verification** · Compare validation on fresh, warmed and evicted targets.

**L10** · Confirmed

Four capture paths duplicate the same image barrier and download sequence.

- **Source** · `libs/platform/sys-vulkan/src/vk/capture_patch.rs:78–88`, `libs/platform/sys-vulkan/src/vk/readback.rs:288–309`
- **Verification** · Compare partial and complete downloads across all four callers after sharing the sequence.

**L11** · Investigate

Errors after a successful queue submission can obscure that a slot still has pending work.

- **Source** · `libs/platform/sys-vulkan/src/vk/submission.rs:304–349`
- **Verification** · Inject failures in completion reporting after submit and verify no early slot reuse.

**L12** · Investigate

Shadow conversion accepts aliased input and destination images. Current WM callers appear separate.

- **Source** · `libs/platform/sys-vulkan/src/vk/shadow.rs:93–157`
- **Verification** · Reject identical resolved images and retain distinct-source conversion coverage.

**L7-capture** · Investigate

An abandoned first readback retains staging but resets damage. A small retry can omit initial full coverage.

- **Source** · `libs/platform/sys-vulkan/src/vk/readback.rs:152–164`, `libs/platform/sys-vulkan/src/vk/canvas.rs:187–198`
- **Verification** · Abandon the initial paint and compare a partial first successful read with full pixels.

**L8b** · Confirmed

The encode path indexes ICC textures directly, so an expired key can panic.

- **Source** · `libs/platform/sys-vulkan/src/vk/output_encode.rs:156`
- **Verification** · Attempt encode after releasing the texture and check for a reported error.

**L8c** · Investigate

Growing a scanout chain lacks the original format check. No production mismatch is established.

- **Source** · `libs/platform/sys-vulkan/src/vk/scanout.rs:50–58`, `libs/platform/sys-vulkan/src/vk/scanout.rs:97–117`
- **Verification** · Attempt growth with a mismatched format and confirm the chain remains usable.

**L62** · Investigate

Shared-memory upload and frame attachment accept objects without verifying logical device identity.

- **Source** · `libs/platform/sys-vulkan/src/vk/shm_source.rs:271–312`, `libs/platform/sys-vulkan/src/vk/dmabuf_frame.rs:315–326`
- **Verification** · Reject cross-device resources before submission and preserve the previous binding on failure.

**L75** · Investigate

Foreign ownership acquisition waits at different pipeline stages across import paths. Required ordering needs confirmation.

- **Source** · `libs/platform/sys-vulkan/src/vk/external/submit.rs:63–66`, `libs/platform/sys-vulkan/src/vk/dmabuf_frame.rs:347–367`
- **Verification** · Verify applicable Vulkan rules and check synchronization diagnostics on supported drivers.

### Image tests

**L13** · Confirmed

Duplicated TIFF fixture editors truncate a SHORT tag and cause the grid-limit test to pass for a different error.

- **Source** · `libs/toolkit/image/tests/tiff.rs:166–224`, `libs/toolkit/image/tests/bombs.rs:29–45`
- **Verification** · Use representable dimensions, assert the specific grid error and check a valid boundary.

**L36** · Confirmed

Packed pixel assertions sit inside a text fence and never run as doctests.

- **Source** · `libs/toolkit/image/src/packed_pixels.rs:5–16`
- **Verification** · Run the trailing-byte cases as Rust tests and check retained capacity.

### Image fixtures

**FIXTURE-01** · Investigate · developer tool changes require owner approval

Seven wallpaper JPEGs have no identified in-tree readers. Two duplicate active toolkit assets and a quality rule expects matching files.

- **Source** · `L14`, `libs/toolkit/image/tests/robustness.rs:23–24`, `tools/dev/src/checks/guards/files.rs:21`
- **Verification** · Check external users before retiring copies and updating guards. Preserve toolkit and journey fixtures.

### Image docs

**L15** · Confirmed

The JPEG example mistakes sampling factors for dimensions and gives an incorrect eighth-scale result.

- **Source** · `libs/toolkit/image/src/jpeg/options.rs:45–50`
- **Verification** · Check both baseline and progressive 33×17 images decode to 5×3.

### TIFF

**L16** · Investigate

Reading a scalar tag decodes the entire element vector and layout checks materialize counts before validation.

- **Source** · `libs/toolkit/image/src/tiff/ifd.rs:127–168`, `libs/toolkit/image/src/tiff/ifd/layout.rs:41–51`
- **Verification** · Measure work for large tag counts and compare scalar and full decode results.

### JPEG

**L17** · Confirmed

The scaled decoder can use zero-filled quantization entries for a missing table.

- **Source** · `libs/toolkit/image/src/jpeg/scaled/header.rs:77–88`, `libs/toolkit/image/src/jpeg/scaled.rs:174–211`
- **Verification** · Compare strict and scaled decoding for missing and zero-valued tables.

**L18** · Investigate

Thumbnail and metadata code repeatedly parse headers and orientation before decoding.

- **Source** · `libs/toolkit/image/src/thumbnail.rs:109–164`, `libs/toolkit/image/src/jpeg.rs:127–172`
- **Verification** · Measure walks and allocation counts for preview and fallback while preserving size checks.

### Files thumbnails

**L19** · Confirmed

A delayed flush acknowledgement can clear a newer dirty state from video thumbnails.

- **Source** · `packages/stilra-files/main/src/app/grid/thumbnails.rs:284–299`, `packages/stilra-files/main/src/app/grid/thumbnails/video.rs:64–100`
- **Verification** · Delay an acknowledgement across navigation and a new video write, then verify persistence.

**L20** · Confirmed

Cache write and flush failures can report success, and trim errors are handled inconsistently.

- **Source** · `packages/stilra-files/ops/src/thumb.rs:168–204`, `packages/stilra-files/ops/src/loader.rs:226–228`
- **Verification** · Inject open, trim, write and flush failures on serial and parallel paths.

### Files tests

**L21** · Confirmed

The opened-file test overwrites the same inode and calls blue red, so it never proves replacement handling.

- **Source** · `packages/stilra-files/ops/src/thumb/parallel.rs:196–219`
- **Verification** · Atomically replace a red file with blue and check descriptor and path pixels separately.

**L115** · Confirmed

A removal test tries to change an already measured size, so the intended sort change never occurs.

- **Source** · `packages/stilra-files/main/src/app/navigation/metadata/tests/removal.rs:34–56`, `packages/stilra-files/core/src/entry/size.rs:85–92`
- **Verification** · Assert fixture sizes and changed order before checking removal and viewport behavior.

### Thumbnail cache

**L22** · Investigate

Lowering only the byte budget rescans the cache per eviction. An oversized insert can displace useful entries.

- **Source** · `libs/toolkit/image/src/thumbnail/memory.rs:50–73`, `libs/toolkit/image/src/thumbnail/memory.rs:135–147`
- **Verification** · Benchmark byte-only shrink and test inserting a tile above the whole budget.

### Thumbnails

**L23** · Investigate

SVG bypasses the caller raster budget and records output dimensions as source size, potentially changing warm-cache policy.

- **Source** · `libs/toolkit/image/src/thumbnail.rs:45–81`, `libs/toolkit/image/src/thumbnail/svg.rs:31–42`
- **Verification** · Compare cold and cached SVG thumbnails with a small caller limit.

### PNG tests

**L24** · Confirmed

Both fixture writers emit too many palette entries for one- and two-bit indexed PNGs.

- **Source** · `libs/toolkit/image/tests/png_writer/mod.rs:230–253`
- **Verification** · Validate palette sizes at each depth and keep malformed inputs as separate negatives.

### Files zoom

**L25** · Confirmed

Grid zoom labels and allowed numeric settings are maintained separately.

- **Source** · `packages/stilra-files/main/src/app/grid.rs:17–23`
- **Verification** · Round-trip every zoom setting through display and persistence.

### Image decoding

**L26** · Investigate

Bounded WebP and ICO decoding repeats frame parsing or resource selection.

- **Source** · `libs/toolkit/image/src/lib.rs:110–140`, `libs/toolkit/image/src/ico.rs:45–68`
- **Verification** · Count parse passes and compare dimensions and rejection behavior.

### GIF

**L27** · Confirmed

The expansion check repeats a weaker bound after proving frame containment.

- **Source** · `libs/toolkit/image/src/gif.rs:89–107`
- **Verification** · Test a small frame on a large canvas and preserve separate allocation limits.

### Wallpaper

**L28** · Confirmed

A rejected ninth frame can evict a valid output before validation finishes.

- **Source** · `libs/toolkit/image/src/published.rs:227–242`, `libs/toolkit/image/src/published/room.rs:8–32`
- **Verification** · Fill the output set and submit an incomplete ninth frame, then verify all previous outputs.

**L29** · Investigate

Detached publication workers can accumulate full frames or publish older frames after newer ones.

- **Source** · `packages/stilra-wallpaper/main/src/screen.rs:205–244`, `libs/toolkit/image/src/shown.rs:54–74`
- **Verification** · Delay the first publish in a rapid sequence and measure retained frames and final state.

**L30** · Confirmed

Cleanup matches temporary names more broadly than the writer creates them.

- **Source** · `libs/toolkit/image/src/published/serve.rs:141–146`, `libs/platform/os/src/atomic.rs:163–175`
- **Verification** · Retain unrelated lookalikes and names containing the marker while removing owned temporary files.

**L31** · Investigate

Transitions can reload a modified source in place of the previously presented pixels.

- **Source** · `packages/stilra-wallpaper/main/src/screen.rs:187–198`, `libs/toolkit/image/src/playlist.rs:143–148`
- **Verification** · Replace the visible file during a long interval and compare the first transition frame.

**L32** · Confirmed

Playlist state records a path before placement succeeds and can retain it after solid fallback.

- **Source** · `libs/toolkit/image/src/playlist.rs:166–182`
- **Verification** · Remove all files during rotation and verify published state matches the solid frame.

**L33** · Investigate

Some workers read configured paths to EOF without the regular-file and size policy used elsewhere.

- **Source** · `libs/toolkit/image/src/pictures.rs:135–141`, `libs/toolkit/image/src/playlist.rs:144`
- **Verification** · Clarify supported inputs and compare loading bounds across wallpaper readers.

### Image scale

**L34** · Confirmed

A tall, narrow source can require a vertical tap vector larger than a gigabyte despite horizontal limits.

- **Source** · `libs/toolkit/image/src/scale/raster/blend.rs:251–258`, `libs/toolkit/image/src/scale.rs:278–288`
- **Verification** · Measure scratch growth for tall and wide fixtures reduced to one pixel.

**L35** · Investigate

Exact integer scaling builds unused floating tables and reconstructs pair tables in each worker.

- **Source** · `libs/toolkit/image/src/scale.rs:303–314`, `libs/toolkit/image/src/scale/raster.rs:196–206`
- **Verification** · Compare allocation and output across serial and parallel exact scaling.

### PNG

**L37** · Confirmed

Encoder and inflater duplicate the Adler checksum update and chunk invariant.

- **Source** · `libs/toolkit/image/src/encode/adler.rs:3–23`, `libs/toolkit/image/src/inflate.rs:40–90`
- **Verification** · Check split updates and band combination against an independent bytewise reference.

**L38** · Investigate

Encoding selects parallelism by height alone and keeps several whole-row scratch buffers even on extreme aspect ratios.

- **Source** · `libs/toolkit/image/src/encode.rs:162–195`, `libs/toolkit/image/src/encode/band.rs:67–83`
- **Verification** · Measure worker count and peak temporary bytes for thin and broad images.

### Image testing

**L39** · Confirmed

Documented SVG thumbnail coverage is absent from the raster-only image decoding target.

- **Source** · `docs/development/hardening.md:15`, `libs/toolkit/image/fuzz/fuzz_targets/image_decode.rs:5–8`
- **Verification** · Compare documented coverage with actual entry points and align them.

### JPEG benchmark

**L40** · Confirmed

The smooth benchmark retains the noisy six-megapixel fixture, distorting memory observations.

- **Source** · `libs/toolkit/image/benches/jpeg.rs:38–43`
- **Verification** · Run cases separately and compare measured peaks with setup outside timing.

### ICC color

**L41** · Investigate

The display path describes relative correction but selects perceptual tags and accepts reverse-only data under a fallback.

- **Source** · `libs/toolkit/color/src/icc.rs:1–3`, `libs/toolkit/color/src/icc.rs:62–84`
- **Verification** · Compare profiles with distinct intent tables and explicit reverse-only expectations.

**L42** · Investigate

GPU consumers request grids through constructors that also build unused CPU lookup tables.

- **Source** · `libs/toolkit/color/src/icc_output.rs:56–60`, `packages/stilra-wm/main/src/render/sdr_output.rs:46–49`
- **Verification** · Measure setup allocations with grid-only preparation and compare texels and CPU correction.

### Journey tests

**L44** · Investigate · developer tool changes require owner approval

An existing wallpaper executable beside the test may be reused without checking freshness.

- **Source** · `libs/support/journey/src/desktop.rs:75–81`, `tools/dev/src/ops/test_crates/journey.rs:31–46`
- **Verification** · Modify wallpaper source and confirm a direct journey run selects a current binary.

### HDR rendering

**L45** · Investigate

The surface output cache appears write-only while an SDR mirror attaches kernels intended for PQ destinations.

- **Source** · `packages/stilra-wm/main/src/render/hdr_surface/gpu.rs:59`, `packages/stilra-wm/main/src/render/hdr_surface/pixels.rs:23–26`
- **Verification** · Trace all callers and compare mirror pixels and construction cost without unused kernels.

### HDR color

**L46** · Investigate

Scalar and accelerated spans use different table sampling rules without a checked error bound at boundaries.

- **Source** · `libs/toolkit/color/src/spans.rs:48–84`, `libs/platform/sys-pixels/src/color_hdr/table.rs:74–91`
- **Verification** · Compare flat and mixed blocks with scalar tails around encoding thresholds.

### YUV

**L47** · Confirmed

Decoder construction and decoding accept separate formats. Empty widths or short destinations can cause panic or partial output.

- **Source** · `libs/toolkit/color/src/yuv/decode.rs:24–34`, `libs/toolkit/color/src/yuv/decode.rs:99–133`
- **Verification** · Exercise zero axes, mismatched formats and short buffers with explicit errors.

**L74** · Investigate

Vulkan and CPU validation disagree about permitted dimensions for packed YUYV.

- **Source** · `libs/platform/sys-vulkan/src/vk/external/planes.rs:73–78`, `libs/toolkit/color/src/yuv/format.rs:57`
- **Verification** · Compare odd width and height acceptance against the documented format rules.

### Color tests

**L48** · Confirmed

Important color and blending checks exist only in a manual example combined with large timing loops.

- **Source** · `libs/toolkit/color/examples/color-check.rs:77–313`
- **Verification** · Run small white, knee, round-trip and premultiplied cases as unit tests.

### Pixels

**L49** · Confirmed

An optional accelerated hash test requires hardware support while its benchmark can silently time a no-op.

- **Source** · `libs/platform/sys-pixels/src/row_hash/tests.rs:216–237`, `libs/platform/sys-pixels/benches/pixels.rs:32–38`
- **Verification** · Exercise supported and portable dispatch and report unavailable benchmarks.

**L50** · Confirmed

Multiple vector routines duplicate rounded alpha scaling with subtly different implementations.

- **Source** · `libs/platform/sys-pixels/src/coverage.rs:106–113`, `libs/platform/sys-pixels/src/fade.rs:96–103`
- **Verification** · Compare all byte combinations against an independent division reference and inspect generated code.

### UI images

**L51** · Confirmed

Aspect fitting rounds differently by component and can turn a valid thin image into an empty rectangle.

- **Source** · `libs/toolkit/ui-core/src/painter/image.rs:6–20`, `libs/toolkit/ui/src/widgets/views.rs:192–206`
- **Verification** · Render extreme portrait and landscape images at small nonempty sizes across callers.

### Raster

**L52** · Investigate

Offscreen or transparent draws can build reduced image levels before determining visibility.

- **Source** · `libs/toolkit/raster/src/pyramid.rs:76–127`, `libs/toolkit/raster/src/effects/sampling.rs:145–149`
- **Verification** · Count allocations on clipped and zero-opacity draws, then verify visible output.

### Vector paths

**L53** · Investigate

Releasing scratch resets the documented cumulative work allowance. Some strokes are charged only after tracing.

- **Source** · `libs/toolkit/raster/src/path.rs:111–121`, `libs/toolkit/raster/src/stroke.rs:294–304`
- **Verification** · Test allowance continuity across scratch release and repeated contours.

### Raster tests

**L54** · Confirmed

Unit tests assert sub-100 ms execution despite existing deterministic work and coverage checks.

- **Source** · `libs/toolkit/raster/src/scan/tests.rs:33–81`, `libs/toolkit/raster/src/scan/tests.rs:217–249`
- **Verification** · Retain deterministic bounds and measure throughput separately under controlled load.

### Shape cache

**L55** · Investigate

The stacked-shape key assumes caller bounds derive from row geometry although both are supplied independently.

- **Source** · `libs/toolkit/ui-core/src/shapes.rs:171–183`, `libs/toolkit/ui-core/src/shapes/cache.rs:24–28`
- **Verification** · Vary bounds with identical rows and compare cached and fresh output.

### Icons

**L56** · Confirmed

Page outlines and icon group membership are maintained in multiple geometry branches.

- **Source** · `libs/toolkit/raster/src/icons/geometry/interface.rs:99–106`, `libs/toolkit/raster/src/icons/geometry/interface.rs:178–184`
- **Verification** · Compare every page variant and enumerate dispatch coverage after sharing the outline.

### UI damage

**L57** · Confirmed

Overflow merges by smallest union rather than least added paint. Documentation also describes a different collapse rule.

- **Source** · `libs/toolkit/ui-core/src/damage.rs:7–12`, `libs/toolkit/ui-core/src/damage.rs:62–68`
- **Verification** · Construct equal-capacity damage where union and incremental area choose different entries.

### UI geometry

**L58a** · Confirmed

Intersection can report a hit for an empty rectangle embedded in another rectangle.

- **Source** · `libs/toolkit/ui-core/src/rect.rs:90–95`
- **Verification** · Compare intersection predicates on empty, negative and positive extents.

### UI scrolling

**L58b** · Investigate

Repeated reveal can oscillate for a cell taller than the viewport, unlike the zero-margin alternative.

- **Source** · `libs/toolkit/ui-core/src/grid.rs:125–136`, `libs/toolkit/ui-core/src/grid.rs:169–180`
- **Verification** · Reveal a 24-pixel cell twice in a 10-pixel viewport and check supported application sizes.

### Regions

**L59** · Confirmed

Caching coverage can append rectangles beyond the documented bound of 256.

- **Source** · `libs/platform/scale/src/region.rs:129–135`, `libs/platform/scale/src/region/tests.rs:165–178`
- **Verification** · Repeat distinct coverage queries after 256 adjacent columns and verify bounded storage.

### UI focus

**L60** · Investigate

Empty focus traversal can invent index zero, and initial and pointer stops differ in validation.

- **Source** · `libs/toolkit/ui-core/src/interact.rs:147–153`, `libs/toolkit/ui-core/src/interact/focus_ring.rs:26–83`
- **Verification** · Test tab traversal with no enabled stops, invalid indices and pointer transitions.

### Time zones

**L61** · Confirmed

Resolving transitions only for the current year misses rules that move a January transition into December.

- **Source** · `libs/platform/time/src/tz_rule.rs:163–205`
- **Verification** · Check year crossings, leap omissions, southern seasons and fractional offsets.

### Shared memory

**L64** · Investigate

Admission, backing tests and probes assume 4096-byte pages despite a runtime page query elsewhere.

- **Source** · `libs/platform/sys-dmabuf/src/shm_dmabuf.rs:27–51`, `libs/platform/sys-vulkan/src/vk/shm_probe.rs:55`
- **Verification** · Confirm platform support and exercise page rounding with multiple page sizes.

**L65** · Confirmed

The sparse-file fallback classifies missing data as a permanent refusal when cachestat is unavailable.

- **Source** · `libs/platform/sys-dmabuf/src/shm_dmabuf/backing.rs:185–215`, `packages/stilra-wm/main/src/render/gpu/shm_holds/failure.rs:19–37`
- **Verification** · Exercise an unpopulated then populated file with cachestat disabled and check retry.

### DMA buffers

**L66** · Investigate

CPU access synchronization retries interruptions but may also need to retry a temporary unavailable result.

- **Source** · `libs/platform/sys-dmabuf/src/dmabuf.rs:119–149`
- **Verification** · Check the supported kernel contract and simulate temporary failures on begin and end.

**L73** · Investigate

Multi-plane images can bind distinct buffers but implicit synchronization retains only the first plane descriptor.

- **Source** · `libs/platform/sys-vulkan/src/vk/external/planes.rs:25–55`, `libs/platform/sys-vulkan/src/vk/dmabuf_texture.rs:267–274`, `libs/platform/sys-vulkan/src/vk/dmabuf_frame.rs:273–277`
- **Verification** · Delay a secondary plane producer and check completion for split and shared storage.

### Worker pool

**L67** · Investigate

Resuming a job panic under the results lock can poison completion handling and discard unrelated outcomes.

- **Source** · `libs/platform/sys-dmabuf/src/pool/background.rs:127–178`
- **Verification** · Combine a panicking job with successful workers and check orderly drain and shutdown.

### Vulkan color

**L68** · Confirmed

ICC upload accepts a one-cell cube although interpolation needs two samples per axis.

- **Source** · `libs/platform/sys-vulkan/src/vk/upload.rs:160–168`, `libs/platform/sys-vulkan/shaders/icc.frag:31–40`
- **Verification** · Reject singleton cubes and check valid two-cell and standard 17-cell grids.

### Vulkan effects

**L69** · Confirmed

Idle cleanup can shift image indices still referenced by live effect handles in the same frame.

- **Source** · `libs/platform/sys-vulkan/src/vk/blur.rs:60–85`, `libs/platform/sys-vulkan/src/vk/effect_pool.rs:63–66`
- **Verification** · Release an idle predecessor and check the current image handle and repeated IDs.

**L70** · Investigate

A partial first write or changed blur kernel can leave cached cells inconsistent with the requested effect.

- **Source** · `libs/platform/sys-vulkan/src/vk/blur_passes.rs:122–145`, `libs/platform/sys-vulkan/src/vk/effect_pool.rs:213–247`
- **Verification** · Compare partial initialization, changed sigma and recording failure against a fresh full blur.

### Vulkan textures

**L71** · Investigate

Moving a texture onto a destination with pending creation or commits can leave bookkeeping for its old contents.

- **Source** · `libs/platform/sys-vulkan/src/vk/canvas/retention.rs:18–31`, `libs/platform/sys-vulkan/src/vk/canvas.rs:216–221`
- **Verification** · Move onto a newly created destination, abandon recording and verify subsequent reuse.

### Vulkan drawing

**L72** · Confirmed

Rounded DMA-buffer drawing drops the crop used by ordinary blits, even with zero radius and no border.

- **Source** · `libs/platform/sys-vulkan/src/vk/quad.rs:121–189`
- **Verification** · Compare nontrivial crops on rounded and ordinary DMA-buffer paths.

### DMA readback

**L76** · Investigate

Completion descriptor readiness can precede the Vulkan fence needed for host pixels, while callers may stop watching early.

- **Source** · `libs/platform/sys-vulkan/src/vk/external.rs:106–109`, `packages/stilra-wm/main/src/commit/dmabuf/fence/ready.rs:193–215`
- **Verification** · Drive descriptor-ready and fence-pending states independently and verify eventual readback.

### Vulkan staging

**L77** · Investigate

Detached staging initializes only active bytes while pool reuse and readback assume initialized capacity.

- **Source** · `libs/platform/sys-vulkan/src/vk/commit_detach.rs:98–114`, `libs/platform/sys-vulkan/src/vk/staging.rs:300–312`
- **Verification** · Recycle a short detached write into a larger transfer and check valid byte ranges.

**L78** · Confirmed

Two pools duplicate capacity rounding and transfer flags although their budgets are intentionally different.

- **Source** · `libs/platform/sys-vulkan/src/vk/staging.rs:9–23`, `libs/platform/sys-vulkan/src/vk/commit_pool.rs:16–43`
- **Verification** · Run both pool test sets across bucket boundaries, reuse and expiry.

### Vulkan imports

**L80** · Investigate

One size-specific or transient host import failure disables future attempts for the entire canvas.

- **Source** · `libs/platform/sys-vulkan/src/vk/host_pixels.rs:226–270`
- **Verification** · Alternate successful and failed sizes and verify retry and reuse of existing imports.

### HDR tests

**L81** · Confirmed

A partial update test hides all changed damage under identical opaque content, allowing a missed update to pass.

- **Source** · `libs/platform/sys-vulkan/tests/vk_hdr_frame.rs:175–218`
- **Verification** · Cross the native-image edge and assert both visible change and untouched pixels.

### Vulkan cache

**L82** · Confirmed

The pipeline cache checks its byte cap after reading or allocating the full candidate.

- **Source** · `libs/platform/sys-vulkan/src/vk/pipeline_cache.rs:31–34`, `libs/platform/sys-vulkan/src/vk/pipeline_cache.rs:106–128`
- **Verification** · Verify oversized file and driver sizes stop before full allocation.

### Vulkan device

**L83** · Investigate

Device selection and extension activation may disagree on foreign ownership support for modifier-enabled devices.

- **Source** · `libs/platform/sys-vulkan/src/vk/device_selection.rs:170–205`, `libs/platform/sys-vulkan/src/vk/device_extensions.rs:8–16`
- **Verification** · Test capability combinations with modifiers, host import and synchronization support varied independently.

### Vulkan startup

**L84** · Investigate

Opening a device always prepares an empty command buffer whose submission API has no identified in-tree caller.

- **Source** · `libs/platform/sys-vulkan/src/vk/command.rs:35–54`, `libs/platform/sys-vulkan/src/vk/device.rs:227`
- **Verification** · Confirm external consumers and measure probe startup before considering lazy allocation.

### App API

**L85** · Investigate

The optional system-services facade has no identified workspace request, but external users may depend on its reexports.

- **Source** · `libs/facade/app/Cargo.toml:44`, `libs/facade/app/src/system_bus.rs:15–20`
- **Verification** · Check SDK examples, CLI, feature builds and external compatibility before changing public names.

### App runtime

**L86** · Investigate

An interrupted subscription refresh can remove unrelated active watches it never visited.

- **Source** · `libs/facade/app/src/subscription.rs:51–110`
- **Verification** · Fail a middle registration and check remaining watches and retry behavior.

### Directory watches

**L87** · Investigate

Renaming a regular ancestor can leave watchers attached to an old subtree despite a replacement at the original path.

- **Source** · `libs/facade/app/src/runtime/directories.rs:143–185`
- **Verification** · Rename a populated ancestor, recreate the original directory and verify fresh notifications.

### Files lists

**L88** · Investigate

An offscreen size result can alter sorted rows before viewport cache invalidation, risking stale content when scrolling back.

- **Source** · `packages/stilra-files/main/src/app/navigation/folder_sizes.rs:140–195`
- **Verification** · Complete offscreen size scans and compare scrolling back with fresh painting at integer and fractional scale.

### Overlay damage

**L89** · Investigate

Fractional buffers round outwards while reported damage can miss a newly painted edge column or row.

- **Source** · `libs/facade/app/src/named/bands.rs:30–47`, `libs/facade/app/src/named/damage.rs:4–10`
- **Verification** · Check all written pixels are covered at width 921 and scale 125 percent.

### Overlay placement

**L90** · Investigate

An output height equal to the requested dialog height can leave measurement pending indefinitely.

- **Source** · `libs/facade/app/src/overlay/place.rs:74–83`
- **Verification** · Replay resize and scale changes that match the dialog height and verify placement converges.

### Text shortcuts

**L91** · Confirmed

Clipboard shortcuts only match lowercase symbols although Caps Lock can deliver uppercase equivalents.

- **Source** · `libs/facade/app/src/text_field.rs:62–70`, `libs/protocol/wlclient/src/seat/keyboard.rs:69–80`
- **Verification** · Run copy, cut, paste and select-all with Caps Lock on and off.

### Overlay wakeups

**L92** · Investigate

Activation waiting can return before draining a readable worker signal and repeatedly wake the event loop.

- **Source** · `libs/facade/app/src/overlay.rs:236–238`, `libs/facade/app/src/overlay/menu.rs:257–261`
- **Verification** · Hold activation pending while a worker completes and count wakeups before timeout.

### Text editing

**L93** · Confirmed

Cut removes the selection even when exporting it to the clipboard fails.

- **Source** · `libs/facade/app/src/text_field/clipboard.rs:138–149`
- **Verification** · Simulate failed clipboard export and verify text and selection survive.

### Files drag

**L94** · Investigate

Video drag previews lose their film presentation when converted to a generic image.

- **Source** · `libs/facade/app/src/drag_icon.rs:69–75`, `packages/stilra-files/main/src/app/ops_ui/clipboard/wayland/drag.rs:138–149`
- **Verification** · Confirm the intended treatment and compare drag previews for image and video sources.

**L120** · Confirmed

The hover cache identifies a drop destination by rectangle, so reordering under a stationary pointer can retain the wrong folder.

- **Source** · `packages/stilra-files/main/src/app/ops_ui/clipboard/wayland/target.rs:150–204`, `packages/stilra-files/main/src/app/navigation/metadata.rs:214–219`
- **Verification** · Insert or remove a folder above a stationary drag and verify the destination under the pointer.

### Shell layers

**L95** · Investigate

Identical-size configure events are coalesced even for layers that may need a fresh copy.

- **Source** · `libs/facade/app/src/driver.rs:147–165`, `libs/facade/app/src/layers.rs:270–275`
- **Verification** · Replay repeated layer configuration after copy loss and check redraw alongside activation-only events.

### Viewer

**L96** · Investigate

Rounded reduction levels can exceed the nominal prefetch budget. A selected oversized image can be decoded twice.

- **Source** · `libs/facade/app/src/image_view/prefetch.rs:155–200`, `libs/toolkit/raster/src/pyramid.rs:76–90`
- **Verification** · Calculate exact rounded bytes and count decodes when selecting a busy oversized neighbor.

### Viewer tests

**L97** · Confirmed

One prefetch test busy-waits without the timeout used elsewhere.

- **Source** · `libs/facade/app/src/image_view/prefetch.rs:340–343`
- **Verification** · Block publication and verify bounded failure with useful cache diagnostics.

### Launcher icons

**L98** · Investigate

A launcher using a differently named sibling icon may retain stale artwork when that icon changes.

- **Source** · `libs/facade/app/src/program_artwork/native/art.rs:75–91`, `libs/facade/app/src/result_artwork/changes.rs:82–93`
- **Verification** · Replace only the referenced sibling icon and verify cached artwork updates.

### Lock screen

**L99** · Confirmed

A method named presented checks scheduling readiness, which can be true without any displayed frame.

- **Source** · `libs/facade/app/src/lock_views.rs:198–202`, `libs/protocol/wlclient/src/buffered_surface.rs:171–173`
- **Verification** · Distinguish no output, unpaced painting, callback readiness and actual presentation.

### Clock

**L100** · Investigate

Minute scheduling and profiling use clocks with different suspend behavior. The test only checks a clock identifier.

- **Source** · `libs/platform/sys/src/event/timer.rs:61–68`, `libs/facade/app/src/minute_clock.rs:85–101`
- **Verification** · Compare elapsed deadlines and refresh after suspend with real and virtual clocks.

### Motion

**L101** · Investigate

Environment speed accepts values outside the configuration range and can leave animation enabled at zero duration.

- **Source** · `libs/facade/app/src/motion.rs:21–27`, `libs/facade/app/src/motion.rs:69–102`
- **Verification** · Test combined session speed, environment overrides and rounded zero durations.

### App CLI

**L102** · Confirmed

The instance parser duplicates usage handling and can panic on non-UTF-8 arguments.

- **Source** · `libs/facade/app/src/instance.rs:39–44`
- **Verification** · Pass an invalid text argument and verify the standard usage exit status.

### App profiling

**L103** · Investigate

First-commit telemetry misses some solid and overlay paths while continuing atomic updates on later commits.

- **Source** · `libs/facade/app/src/profiling.rs:193–200`, `libs/facade/app/src/layers/frame.rs:79–102`
- **Verification** · Compare milestone coverage across equivalent startup paths and measure steady-state overhead.

### Shared search

**SEARCH-01** · Implemented · worker timings recorded

Seek and Files share traversal, query handling, matching and ranking. See [shared search criteria](#shared-search-criteria) for the implementation, timing results and limitations.

- **Source** · `L104`, `libs/services/desktop/src/search.rs:85–232`, `libs/services/desktop/src/search/rank.rs:25–125`, `libs/services/desktop/src/search/files.rs:102–179`
- **Verification** · Exercise both real consumers with exact, prefix, unordered tokens, typo and activity ties. Preserve the 17 passing Seek library tests and compare first-hit, completion and warm-query times.

### Files search

**SEARCH-02** · Implemented · large-tree keyboard and worker timings recorded

The [Files worker](../packages/stilra-files/ops/src/lanes/search.rs) runs cancellable recursive search from the current folder. Retain every match with its native path and show its parent context. Preserve hidden and accent settings and keep portal filtering and path completion local.

- **Source** · `L104`, `packages/stilra-files/core/src/entry/view.rs:8–19`, `packages/stilra-files/main/src/app/input.rs:91–119`, `packages/stilra-files/ops/src/lanes.rs:124–181`
- **Verification** · Test deep and duplicate names, hidden entries, link cycles, inaccessible folders, stale generations, Escape and navigation. Verify open, rename, drag and delete target the selected path and measure first match, completion and input latency on large trees.

**L122** · Confirmed

Caret, selection and blur events can rebuild an unchanged filter and reset the result cursor.

- **Source** · `packages/stilra-files/main/src/app/pathbar.rs:234–278`, `packages/stilra-files/main/src/app/window/focus.rs:34–39`
- **Verification** · Track query revisions and selection through Ctrl+A, pointer selection and blur without text changes.

### Search benchmark

**L105** · Confirmed

A newly seeded search benchmark failed its warm-cache check before directory timestamps settled. A fixed delay does not ensure persistence.

- **Source** · `libs/services/desktop/benches/search.rs:69`, `libs/services/desktop/src/search/cache.rs:73–88`
- **Verification** · Use an isolated fixture and verify readiness explicitly. Compare fresh and settled starts against a known deep hit.

### Seek

**L106** · Investigate

Remembered absolute paths can extend search results beyond the documented home and Steam roots.

- **Source** · `docs/usage/capture.md:14`, `libs/services/desktop/src/search/rank.rs:245–280`
- **Verification** · Test a remembered path outside both roots and document Seek policy separately from rooted Files search.

**L107** · Investigate

A Steam library inside a visible home subtree may be reached through both search roots.

- **Source** · `libs/services/desktop/src/search/steam.rs:9–53`, `libs/services/desktop/src/search/files.rs:66–90`
- **Verification** · Count directory visits and duplicate results for nested and separate roots on cold and warm starts.

### File picker

**L108** · Confirmed

Save confirmation runs filesystem probes on the input thread. Some errors look like an unresolved confirmation.

- **Source** · `packages/stilra-files/main/src/app/picker/input.rs:130–143`, `packages/stilra-files/main/src/app/picker/save.rs:124–136`
- **Verification** · Delay filesystem replies and test missing parent, directory, broken link and permission failures.

**L109** · Investigate

Selection lookup can scan the whole filtered listing on a paint or key event.

- **Source** · `packages/stilra-files/main/src/app/picker/input.rs:95–117`
- **Verification** · Measure empty and final-row selection with 100,000 entries during editing.

**L110** · Confirmed

A preference save failure after choosing paths can cause the caller to discard the accepted result.

- **Source** · `packages/stilra-files/main/src/app/instance.rs:110–117`, `libs/services/desktop/src/file_picker.rs:295–311`
- **Verification** · Fail width persistence after valid selection and verify paths still reach the caller.

**L111** · Investigate

Picker mode installs a signal watch but may never drain it while termination signals remain blocked.

- **Source** · `packages/stilra-files/main/src/app/instance.rs:41–47`, `packages/stilra-files/main/src/app/instance.rs:101–108`
- **Verification** · Check orderly termination of idle and busy picker processes alongside regular Files.

### Files navigation

**L112** · Confirmed

Creation tracking retains only a basename and can select an unrelated item after failure or a directory change.

- **Source** · `packages/stilra-files/main/src/app/ops_ui/names.rs:334–339`, `packages/stilra-files/main/src/app/navigation/metadata.rs:241–259`
- **Verification** · Fail or hide a creation and enter another folder with the same basename.

**L114** · Investigate

Navigation dismisses edits before listing submission and can silently lose the request if the queue rejects it.

- **Source** · `packages/stilra-files/main/src/app/navigation.rs:153–196`
- **Verification** · Reject a listing request and check draft preservation and visible failure.

### Files sizes

**L113** · Confirmed

Cached directory totals trust shallow modification times that can stay unchanged after deeper file edits.

- **Source** · `packages/stilra-files/main/src/app/navigation/size_cache.rs:31–65`, `packages/stilra-files/ops/src/listing/sized.rs:34–92`
- **Verification** · Grow a nested file while away and revisit a size-sorted folder to verify totals and order.

### Files reveal

**L116** · Investigate

Initial reveal depends on a tracing timestamp that painting can consume independently of navigation.

- **Source** · `packages/stilra-files/main/src/app/instance/request.rs:121–138`, `packages/stilra-files/main/src/app/navigation.rs:295`
- **Verification** · Exercise initial reveal with tracing disabled and with a paint before request dispatch.

### Files paste

**L117** · Confirmed

Anonymous paste placeholders can match a late reply or failure to another request and reorder queued operations.

- **Source** · `packages/stilra-files/main/src/app/ops_ui/clipboard.rs:27–37`, `packages/stilra-files/main/src/app/ops_ui/clipboard.rs:81–119`
- **Verification** · Delay paste A, enqueue undo, fail paste B and assert original queue order and targets.

### Files operations

**L118** · Confirmed

A rejected operation can still report acceptance to drag-and-drop and recursively drain waiting jobs.

- **Source** · `packages/stilra-files/main/src/app/ops_ui/queue.rs:10–45`, `packages/stilra-files/main/src/app/ops_ui/clipboard/wayland.rs:295–299`
- **Verification** · Saturate the operation lane and check offer completion, errors and remaining job order.

### Files rename

**L119** · Confirmed

A removed rename target can leave an editor over the unrelated first row.

- **Source** · `packages/stilra-files/main/src/app/ops_ui/names.rs:37–90`, `packages/stilra-files/main/src/app/navigation/metadata/apply.rs:96`
- **Verification** · Delete a rename target externally and verify cancellation while retaining new-file placement.

### Files keyboard

**L121** · Confirmed

Typing with sidebar focus can start a query and highlight a list result while Enter or arrows still act on the sidebar.

- **Source** · `packages/stilra-files/main/src/app/input/keys.rs:108–153`, `packages/stilra-files/main/src/app/input/focus.rs:92–96`
- **Verification** · Test typing, Ctrl+F, Tab, arrows and Enter from both sidebar and list focus.

### Files sidebar

**L123** · Investigate

Resize dragging can survive lost focus when the application misses the release event.

- **Source** · `packages/stilra-files/main/src/app/input/sidebar_grip.rs:39–55`, `packages/stilra-files/main/src/app/window/focus.rs:21–42`
- **Verification** · Press the grip, leave or lose focus and return without a local release.

### Files selection

**L124** · Investigate

Marquee edge scrolling repeatedly scans the growing selected range and copies selection even on an empty click.

- **Source** · `packages/stilra-files/main/src/app/input/marquee.rs:77–85`, `packages/stilra-files/main/src/app/input/marquee.rs:175–221`
- **Verification** · Measure per-tick work across 100,000 rows, reverse direction and compare selection.

### Files watches

**L125** · Investigate

Concurrent directory and sidebar watchers can share an underlying watch descriptor whose removal affects another consumer.

- **Source** · `packages/stilra-files/main/src/app/services.rs:143–151`, `libs/platform/sys/src/inotify/directory.rs:94–117`
- **Verification** · Overlap bookmark and listing watches for one directory, cancel one and check remaining events.

### Files icons

**L126** · Investigate

Late or failed listing replies can trigger another full icon scan of the current folder.

- **Source** · `packages/stilra-files/main/src/app/services/replies.rs:28–41`, `packages/stilra-files/main/src/app/navigation.rs:218–222`
- **Verification** · Delay several obsolete listings and count type resolutions on a large active folder.

**L127** · Investigate

A permanent first-seen type set can fill before later folders are visited and can outlive cached artwork.

- **Source** · `packages/stilra-files/main/src/app/list/types.rs:78–97`, `libs/toolkit/icons/src/file_art.rs:72–111`
- **Verification** · Exceed 512 keys, force artwork eviction and verify new and returning types recover.

### Files menus

**L128** · Investigate

An archive probe can survive dismissal or a selection change and open a stale context menu.

- **Source** · `packages/stilra-files/main/src/app/input/pointer/context.rs:30–37`, `packages/stilra-files/main/src/app/ops_ui/extract.rs:108–145`
- **Verification** · Delay probing, then press Escape or select another row and check the old response is ignored.

**L129** · Investigate

Submenu hit testing reconstructs requested position instead of using the compositor’s flipped or shifted placement.

- **Source** · `packages/stilra-files/main/src/app/menu/submenu.rs:155–162`, `packages/stilra-files/main/src/app/window.rs:148–165`
- **Verification** · Open near screen edges and move into the actual child popup without premature dismissal.

### Files timing

**L130** · Investigate

Automated time scaling uses opposing conventions for submenu delays, edge scrolling and bookmark motion.

- **Source** · `libs/platform/os/src/time.rs:5–30`, `packages/stilra-files/main/src/app/input/marquee/edge.rs:38–41`, `packages/stilra-files/main/src/app/sidebar/bookmarks/gap.rs:192`
- **Verification** · Define intended gesture scaling and compare behavior at unit and accelerated time.

### Files actions

**L131** · Confirmed

A background custom action receives the open directory as if it were a file and runs in its parent.

- **Source** · `packages/stilra-files/main/src/app/input.rs:154–181`, `packages/stilra-files/main/src/app/menu/commands.rs:111–114`, `packages/stilra-files/main/src/app/menu/run.rs:15–25`
- **Verification** · Compare working directories for background, folder and selected-file actions.

**L132** · Confirmed

Configuration accepts more than sixteen applicable actions but menu construction silently drops the overflow.

- **Source** · `packages/stilra-files/main/src/app/menu/layout.rs:47–81`, `packages/stilra-files/main/src/app/menu/rows.rs:257–277`
- **Verification** · Configure seventeen distinct background commands and check accessibility or an explicit limit warning.

### Files benchmarks

**L133** · Confirmed

The large filter benchmark uses an empty query and misses ranked updates and duplicate path handling.

- **Source** · `packages/stilra-files/core/benches/listing.rs:24–46`, `packages/stilra-files/core/benches/metadata_batches.rs:24–72`
- **Verification** · Measure repeated nonempty queries, duplicate basenames and tail latency separately from listing construction.

### Files settings

**L134** · Confirmed

A malformed hidden-device setting can clear the existing device filter while configuration still reports success.

- **Source** · `packages/stilra-files/main/src/app/theme.rs:110–115`, `packages/stilra-files/main/src/app/theme.rs:187–205`
- **Verification** · Reload a balanced device block with an invalid quoted value and verify the previous filter remains.

### Files suspension

**L135** · Investigate

A withheld frame callback on a hidden window can postpone memory trimming and rearm a timer every second.

- **Source** · `packages/stilra-files/main/src/app/paint/idle.rs:37–48`, `packages/stilra-files/main/src/app/services.rs:230–246`
- **Verification** · Suspend with a frame pending and measure wakeups, retained memory and successful resume.

### Files flash

**L136** · Investigate

Window close can stop the application before an active disk write receives the cancellation acknowledgement awaited by the dialog.

- **Source** · `packages/stilra-files/main/src/app/window.rs:171–175`, `packages/stilra-files/main/src/app/services.rs:166–182`, `libs/services/udisks/src/flash.rs:111–129`
- **Verification** · Use a simulated writer to compare close and cancel during write and verification.

**L137** · Investigate

Unplug failure followed by a queued cancel can deliver two terminal events and obscure the reason for failure.

- **Source** · `libs/services/udisks/src/flash/worker.rs:138–168`, `libs/services/udisks/src/flash/worker.rs:64–69`
- **Verification** · Replay unplug and write completion in both orders and require one meaningful outcome.

### Linux devices

**L138** · Confirmed

Five libraries repeat Linux device-number unpacking and depend on the same system layer.

- **Source** · `libs/platform/os/src/mountinfo.rs:22–23`, `libs/services/udisks/src/model.rs:116–120`, `libs/services/login/src/seat.rs:21–22`
- **Verification** · Compare a shared major and minor decoder with independent low and high bit cases.

### Files journeys

**L139** · Investigate

The removable-drive fixture overrides Files mount data but UDisks still consults host mount data, making results machine-dependent.

- **Source** · `packages/stilra-files/main/tests/journeys/journey_removable.rs:61–72`, `libs/services/udisks/src/flash/targets.rs:152`
- **Verification** · Use isolated device snapshots for both consumers and verify consistent simulated drive eligibility.

### Disk images

**L140** · Confirmed

Raw images retain their initial length. If the source grows, write and verification can both succeed on only the original prefix.

- **Source** · `libs/platform/disk-image/src/lib.rs:111–202`
- **Verification** · Append to a temporary source after opening and verify a changed image cannot report complete success.

**L141** · Investigate

Scratch selection can stop at an openable directory with no headroom or skip a reservation when available space is unknown.

- **Source** · `libs/platform/disk-image/src/lib.rs:207–241`
- **Verification** · Simulate an exhausted first candidate, fallback space and a failed capacity query.

### Device sidebar

**L142** · Investigate

Eject uses per-drive power capability without the sibling-device consideration already used by flash selection.

- **Source** · `packages/stilra-files/main/src/app/sidebar/devices/rows.rs:39–45`, `libs/services/udisks/src/flash/targets.rs:258–270`
- **Verification** · Model two drives sharing power and verify intended behavior when one is active.

**L143** · Confirmed

Extraction browsing hides the device error row while retaining its layout and clickable region.

- **Source** · `packages/stilra-files/main/src/app/sidebar/devices.rs:54–79`, `packages/stilra-files/main/src/app/sidebar/devices.rs:227`
- **Verification** · Trigger a simulated mount error while selecting an extraction destination and check visible feedback and hit areas.

### Files workers

**L144** · Investigate

Device and clipboard tasks share a reserved loader token, making future cancellation ambiguous.

- **Source** · `packages/stilra-files/main/src/app/sidebar/devices/events.rs:170`, `packages/stilra-files/main/src/app/ops_ui/clipboard.rs:63`
- **Verification** · Exercise overlapping tasks and confirm cancellation can address only the intended request.

### Files animation

**L145** · Investigate

A late selection frame can reach the final value without requesting the repaint needed to display it.

- **Source** · `packages/stilra-files/main/src/app/sidebar/mod.rs:109–148`, `packages/stilra-files/main/src/app/sidebar/selection.rs:35–53`
- **Verification** · Delay the final frame beyond easing expiry and compare with a fresh sidebar paint.

### Bookmarks

**L146** · Confirmed

A rejected bookmark write remains pending without a scheduled retry and can be discarded on exit.

- **Source** · `packages/stilra-files/main/src/app/sidebar/bookmarks.rs:193–252`, `packages/stilra-files/main/src/app/services.rs:166–182`
- **Verification** · Reject the first enqueue and verify retry, visible failure and predictable close behavior.

**L147** · Confirmed

Short-circuit evaluation prevents the drag gap from recording movement and scheduling its final update.

- **Source** · `packages/stilra-files/main/src/app/sidebar/bookmarks/gap.rs:43–51`, `packages/stilra-files/main/src/app/ops_ui/clipboard/wayland/target.rs:238`
- **Verification** · Hold the pointer still during gap animation and check final offsets and deadline removal.

### Files shares

**L148** · Confirmed

Narrow sidebars hide host details so identically named shares on different machines look the same.

- **Source** · `packages/stilra-files/main/src/app/sidebar/paint.rs:166–185`, `packages/stilra-files/main/src/app/sidebar/network/tests.rs:19–47`
- **Verification** · Render two matching share names at minimum width and verify host identification.

### Files errors

**L149** · Confirmed

File error messages parse a combined path and error string, so punctuation or familiar error words in filenames can change the displayed reason.

- **Source** · `packages/stilra-files/ops/src/fileops/engine.rs:140–203`, `packages/stilra-files/main/src/app/ops_ui/dialog/human.rs:27–66`
- **Verification** · Use a missing source whose name contains a colon and space-related text, then verify both filename and actual cause.

### Keymap tests

**L150** · Confirmed

Reference comparisons stop at key code 255 despite broader compiler support and higher codes in fixtures.

- **Source** · `libs/platform/keymap/src/compile/mod.rs:44–55`, `libs/platform/keymap/tests/layouts.rs:96–113`
- **Verification** · Compare representative higher defined keys and modifier states with a pinned reference.

**L152** · Investigate

Prefix tests disregard most parse results and leave expected handling of a missing outer delimiter unclear.

- **Source** · `libs/platform/keymap/tests/hostile.rs:52–77`, `libs/platform/keymap/src/parse/mod.rs:62–84`
- **Verification** · Specify which incomplete inputs must be rejected and separate those assertions from no-panic checks.

### Keymaps

**L151** · Confirmed

An unknown named symbol and the explicit wildcard share a representation, allowing an unknown rule to affect unrelated keys.

- **Source** · `libs/platform/keymap/src/parse/compat.rs:92–109`, `libs/platform/keymap/src/compile/bindings.rs:127–196`
- **Verification** · Place an unknown symbol before a specific rule and verify repeat and modifier behavior alongside a true wildcard.

### UI tests

**L153** · Confirmed

Caption wrapping tests can silently skip without a host font and use only ASCII width comparisons.

- **Source** · `libs/toolkit/ui/tests/caption_wrap.rs:10–53`
- **Verification** · Use a bundled font and assert visible breaks and truncation for punctuation and combining marks.

### Scrolling

**L154** · Investigate

The same wheel distance can produce different travel when split into fine events because acceleration depends on event partitioning.

- **Source** · `libs/toolkit/ui-core/src/scroll/feed.rs:34–58`, `libs/toolkit/ui-core/src/scroll.rs:178–197`
- **Verification** · Compare one notch with eight eighth-notch events at controlled intervals and define acceleration expectations.

### Overlay motion

**L155** · Confirmed

At the slowest allowed speed the fade exceeds the overlay lifetime, so the first frame is already dimmed.

- **Source** · `libs/facade/app/src/timed_overlay.rs:165–174`, `libs/facade/app/src/timed_overlay.rs:210–234`
- **Verification** · Check start opacity and disappearance at slow, default and disabled motion with short lifetimes.

### Lock motion

**L156** · Investigate

Shake keeps a fixed duration while reveal and pop follow the configured nonzero motion speed.

- **Source** · `libs/facade/lock-screen/src/shake.rs:19–29`, `packages/stilra-lock/main/src/app.rs:306`
- **Verification** · Confirm intended accessibility behavior across slow, fast and disabled motion in lock and greeter views.

**L157** · Confirmed

Leaving during reveal restarts from full visibility and can abruptly show previously hidden card and chrome.

- **Source** · `libs/facade/lock-screen/src/motion.rs:137–145`, `libs/facade/lock-screen/src/motion.rs:202–223`
- **Verification** · Reverse reveal at several timestamps and compare opacity and offsets immediately before and after.

### Lock rendering

**L158** · Confirmed

Lock and sign-in views duplicate band geometry, temporary resizing, painting and transfer logic.

- **Source** · `libs/facade/lock-screen/src/lib.rs:137–190`, `libs/facade/lock-screen/src/sign_in/screen.rs:159–227`
- **Verification** · Compare full and partial fractional-scale rendering around rows 63, 64 and the bottom edge.

### Greeter

**L159** · Investigate

Resetting unblur with an unchanged backdrop revision can leave sharp pixels outside a partial repaint.

- **Source** · `libs/facade/lock-screen/src/sign_in/screen.rs:63–72`, `libs/facade/lock-screen/src/sign_in/screen.rs:166–175`
- **Verification** · Reset a positive unblur amount during a partial draw and compare with a fresh full frame.

### Greeter wallpaper

**L160** · Investigate

The fallback for translucent fill images can replace the configured background color with the greeter theme when no published frame is available.

- **Source** · `libs/facade/lock-screen/src/wallpaper/config.rs:197–235`, `libs/facade/lock-screen/src/wallpaper.rs:45–55`, `libs/facade/lock-screen/src/sign_in/screen.rs:133–147`
- **Verification** · Compare fallback and published pixels with distinct configured and theme colors through blur transitions.

### Text cache

**L161** · Investigate

Fitted labels can share physical width and style at different scales although ellipsis calculations still depend on exact scale.

- **Source** · `libs/toolkit/ui-core/src/text/mod.rs:294–310`, `libs/toolkit/ui-core/src/text/fit.rs:109–111`
- **Verification** · Alternate scales 120 and 124 with matching physical widths and compare fresh and cached labels.

**L162** · Confirmed

Fitted, wrapped and end-label caches retain original long strings and can keep one entry above budget.

- **Source** · `libs/toolkit/ui-core/src/text/cache.rs:66–101`, `libs/toolkit/ui-core/src/text/mod.rs:303–325`
- **Verification** · Insert oversized keys and measure retained bytes and eviction cost after repeated fitting.

**L163** · Investigate

Labels can retain color glyph pixels after glyph eviction while reported cache bytes count only label structures and remaining glyph entries.

- **Source** · `libs/toolkit/ui-core/src/text/label.rs:69–95`, `libs/toolkit/font/src/glyph_cache.rs:102–139`
- **Verification** · Exceed glyph limits with distinct color labels, count unique live allocations and verify release on clear.

## Applications and compositor

### HDR rendering in applications

**P01** · Investigate

The split-display HDR comparison samples the SDR attachment, so a change confined to PQ output can escape detection.

- **Source** · `packages/stilra-wm/main/src/render/views/tests/hdr.rs:61–92`, `packages/stilra-wm/main/src/render/views/tests.rs:84–109`
- **Verification** · Change only the split-view PQ result and confirm the comparison fails.

**P02** · Investigate

Native HDR content may use committed geometry or opacity while the rest of the window animates.

- **Source** · `packages/stilra-wm/main/src/commit/apply/steps.rs:274`, `packages/stilra-wm/main/src/render/animation/hooks.rs:279–306`
- **Verification** · Freeze zoom, swipe and retile transitions. Compare geometry and opacity inside both old and new bounds.

**P03** · Investigate

An invisible textured overlay can still influence whether lower translucent HDR content keeps its native path.

- **Source** · `packages/stilra-wm/main/src/render/hdr_surface/foreground.rs:14–26`, `packages/stilra-wm/main/src/render/hdr_surface/paths.rs:55–99`
- **Verification** · Compare partial and complete redraws with zero opacity, textured overlays and effects toggled independently.

**P04** · Investigate

Image.output appears to be initialized and cleared without a reader.

- **Source** · `packages/stilra-wm/main/src/render/hdr_surface.rs:25`, `packages/stilra-wm/main/src/render/hdr_surface/gpu.rs:59`
- **Verification** · Check all image constructors and fallback readers before removing the field.

**P05** · Investigate

String comparisons and repeated eligibility rules make HDR path selection harder to keep consistent.

- **Source** · `packages/stilra-wm/main/src/render/hdr_surface.rs:29`, `packages/stilra-wm/main/src/render/hdr_surface/paths.rs:170–195`
- **Verification** · Verify path names and matching gain rules for animated windows and fullscreen copies.

**P06** · Investigate

Repeated surface traversal and transform setup may increase frame cost on deep stacks.

- **Source** · `packages/stilra-wm/main/src/render/hdr_surface/paths.rs:36–37`, `packages/stilra-wm/effects/src/scene.rs:70–91`
- **Verification** · Measure deep window stacks after warm-up, including allocations and frame time.

### Display planes

**P07** · Investigate

An adaptive buffer shrink can retire the slot just selected for drawing. Production reachability remains open. See KMS-01 and L5.

- **Source** · `packages/stilra-wm/kms/src/gpu_target.rs:139–145`, `packages/stilra-wm/main/src/backend/kms/scanout/composed.rs:282–303`
- **Verification** · Verify selection after 1,200 quiet frames in adaptive mode. Check pending-flip gating and fixed-depth controls.

**P08** · Investigate

An optional overlay returning to composition can expose stale primary pixels outside the triggering popup.

- **Source** · `packages/stilra-wm/main/src/render/planes/scene.rs:98–186`, `packages/stilra-wm/kms/src/planes/planner.rs:130–160`
- **Verification** · Compare retained primary to full after minimal popup damage across lease types.

**P09** · Investigate

The optional plane planner tests cursor overlap at the desktop origin even when the software cursor is elsewhere.

- **Source** · `packages/stilra-wm/main/src/render/planes/scene.rs:175–181`, `packages/stilra-wm/kms/src/planes.rs:174–193`
- **Verification** · Move a cursor over an overlay away from the origin with the cursor plane enabled and disabled.

**P10** · Investigate

A refused direct scanout request may leave the fallback without the client pixels it needs.

- **Source** · `packages/stilra-wm/main/src/backend/kms/draw/steps.rs:233–245`, `packages/stilra-wm/main/src/render/direct.rs:326–347`
- **Verification** · Reject unreadable primary then idle, require valid retry or safe fallback.

**P11** · Investigate

Importing an overlay can evict a framebuffer already chosen for the same unsubmitted request.

- **Source** · `packages/stilra-wm/main/src/backend/kms/scanout/import.rs:32–89`, `packages/stilra-wm/main/src/backend/kms/scanout.rs:272–318`
- **Verification** · Fill 16 cache entries and track selected framebuffer IDs through import, cancellation and flip completion.

**P12** · Investigate

The planner infers plane stacking and blending from incomplete or inherited hardware properties.

- **Source** · `packages/stilra-wm/kms/src/scanout/caps.rs:39–44`, `packages/stilra-wm/kms/src/planes.rs:195–219`
- **Verification** · Compare overlapping overlays with tied stacking positions, inherited alpha, rotation and neutral controls.

**P13** · Investigate

Fallback from a cropped primary plane may retain its previous source offset.

- **Source** · `packages/stilra-wm/main/src/backend/kms/scanout/show.rs:47–58`, `packages/stilra-wm/main/src/backend/kms/scanout.rs:286–296`
- **Verification** · Switch from a cropped primary to a fallback buffer and inspect both source offsets.

**P14** · Investigate

Cursor refusal and coordinate translation differ between plane planning, final request assembly and the fake device.

- **Source** · `packages/stilra-wm/main/src/backend/kms/draw/steps.rs:222–244`, `packages/stilra-wm/main/src/backend/kms/scanout.rs:189–211`
- **Verification** · Record actual cursor properties after refusal on two displays and compare with the fake device.

**P15** · Confirmed

A successful cursor-only update can submit the previous framebuffer while marking the new image as displayed.

- **Source** · `packages/stilra-wm/main/src/backend/kms/cursor.rs:61–100`, `packages/stilra-wm/main/src/backend/kms/cursor/plane.rs:174–181`
- **Verification** · Capture request IDs and rollback across image generation, HDR key, hide, failed submit and retry.

**KMS-01** · Investigate

Alias of P07 and L5. Acquisition precedes buffer retirement. Confirm whether the live compositor can reach a stale slot.

- **Source** · `packages/stilra-wm/kms/src/gpu_target.rs:139–145`, `packages/stilra-wm/main/src/backend/kms/scanout/composed.rs:282–303`, `L5`
- **Verification** · Verify selection after 1,200 quiet frames in adaptive mode. Check pending-flip gating and fixed-depth controls.

### Rendering and buffers

**P16** · Investigate

Equivalent partial blur dependencies may be visited repeatedly as overlapping layers increase.

- **Source** · `packages/stilra-wm/main/src/render/gpu/propagation.rs:161–242`, `packages/stilra-wm/main/src/render/gpu/effects.rs:115–139`
- **Verification** · Measure work and retained capacity, preserve halo order and independent pixel oracle.

**P17** · Investigate

Blur traversal tests build cache keys differently from the animated production renderer.

- **Source** · `packages/stilra-wm/main/src/render/gpu/effects/propagation_test_support.rs:6–25`, `packages/stilra-wm/main/src/render/gpu/effects.rs:231–264`
- **Verification** · Replay retained and animated geometry with real metadata and independent frame reference.

**P18** · Investigate

Panel drawing manually partitions a rectangle despite an existing ordered subtraction helper.

- **Source** · `packages/stilra-wm/main/src/render/gpu/scene/draw/panel.rs:67–107`, `libs/platform/scale/src/rect.rs:97–138`
- **Verification** · Check empty, partial, saturating edges and ordered remainder under transforms.

**P19** · Investigate

A workspace swipe can damage only the chosen output while drawing or occluding beyond its boundary.

- **Source** · `packages/stilra-wm/main/src/render/animation/workspace_swipe.rs:45–131`, `packages/stilra-wm/main/src/render/gpu/scene.rs:159–181`
- **Verification** · Partially slide a workspace across two displays. Compare staggered damage with a complete redraw.

**P20** · Investigate

Failed lazy readback may install an empty CPU image that later partial updates treat as current.

- **Source** · `packages/stilra-wm/main/src/commit/lazy_leave.rs:53–92`, `packages/stilra-wm/main/src/render/gpu/lazy.rs:94–129`
- **Verification** · Inject failed read after completion, test source recovery or lost/repaint and single-pixel successor.

**P21** · Investigate

Successive overlapping shared-memory uploads lack an explicit ordering dependency between writes.

- **Source** · `packages/stilra-wm/main/src/commit/shm_gpu.rs:104–174`, `libs/platform/sys-vulkan/src/vk/upload.rs:85–105`
- **Verification** · Check repeated, overlapping and disjoint commits preserve union and deadlines, validate ordering.

**P22** · Investigate

An expired shared-memory hold can lose its pending image if CPU staging fails.

- **Source** · `packages/stilra-wm/main/src/render/gpu/shm_holds.rs:137–179`, `packages/stilra-wm/main/src/render/gpu/shm_holds.rs:223–236`
- **Verification** · Test expiry and destruction with failed staging, avoid returning previous texture as current.

**P23** · Investigate

Disabling shared-memory import still opens the device before checking the setting.

- **Source** · `packages/stilra-wm/gpu/src/shm_import.rs:24–27`
- **Verification** · Count calls to opener and probe under disabled configuration.

**P24** · Investigate

Import preparation and application duplicate state decisions for retries and refused slots.

- **Source** · `packages/stilra-wm/main/src/render/gpu/shm_holds/imports/expect.rs:12–31`, `packages/stilra-wm/main/src/render/gpu/shm_holds/imports.rs:118–178`
- **Verification** · Compare imported, refused and retry behavior across prepare and apply.

### Rail and calendar

**P25** · Confirmed

Shift+Tab moves forward on the rail.

- **Source** · `packages/stilra-panel/main/src/input/keyboard.rs:260–290`
- **Verification** · Check Tab and Shift+Tab with hidden widgets and compare the focus ring after each move.

**P26** · Investigate

The calendar guide conflates rollover with manual month navigation. Preserve the intentional reset on manual navigation.

- **Source** · `docs/usage/panel.md:26`, `packages/stilra-panel/main/src/dashboard/calendar.rs:101–112`
- **Verification** · Clarify wording and preserve manual navigation reset, repeated minute ticks and rollover.

**P27** · Investigate

Selecting a day in an adjacent month can leave keyboard focus on a different date.

- **Source** · `packages/stilra-panel/main/src/dashboard/calendar.rs:52–78`, `libs/platform/time/src/month_selection.rs:61–66`
- **Verification** · Repeat Enter on previous and next month, include Today rollover.

**P28** · Confirmed

Workspace pills and status controls overlap on a rail 480 logical pixels tall.

- **Source** · `packages/stilra-panel/main/src/rail/widgets.rs:104–119`, `packages/stilra-panel/main/src/rail/widgets/status.rs:50–78`
- **Verification** · Exercise ten workspaces and five indicators on a short rail. Verify the hit at (36, 256) and overflow behavior.

**P29** · Investigate

Rebuilding a rail after changes to apps or workspaces can move keyboard focus to a different item.

- **Source** · `packages/stilra-panel/main/src/render/screen/reflow.rs:40–85`, `packages/stilra-panel/main/src/rail/widgets.rs:154–163`
- **Verification** · Check stable identities through insertion, removal and equal length reorder.

**P30** · Investigate

Rail dimensions and clock formatting have multiple definitions that can drift apart.

- **Source** · `packages/stilra-panel/main/src/rail/paint.rs:25`, `packages/stilra-panel/main/src/render/sync.rs:151–152`
- **Verification** · Compare reserved and rendered width, 12/24 hour output with unchanged visual fixtures.

### Dashboard

**P31** · Confirmed

A change in visible dashboard tiles can index the control list with a Lock or Power header slot and crash the panel.

- **Source** · `packages/stilra-panel/main/src/dashboard/drawer/tiles.rs:188–213`, `packages/stilra-panel/main/src/dashboard/drawer/header.rs:5–19`
- **Verification** · Focus each header action and add a microphone tile. Include an unchanged visibility list with only media state changed.

**P32** · Confirmed

Reverse navigation at the first drawer slot returns to the first slot instead of wrapping to the last.

- **Source** · `packages/stilra-panel/main/src/dashboard/drawer/header.rs:100–112`, `packages/stilra-panel/main/src/input/keyboard.rs:224–244`
- **Verification** · Check forward and reverse wrap across header slots and hidden controls alongside P25.

**P33** · Investigate

A hidden media timeline may keep keyboard focus and respond to seek commands.

- **Source** · `packages/stilra-panel/main/src/dashboard/drawer/layout.rs:151–182`, `packages/stilra-panel/main/src/dashboard/drawer/media.rs:34–68`
- **Verification** · Test 63 and 64 px transport rows, collapse then adjust without hidden seek.

**P34** · Investigate

The dashboard battery indicator can omit external power when the battery is connected but not charging.

- **Source** · `packages/stilra-panel/main/src/dashboard/popup/control.rs:5–19`, `packages/stilra-panel/main/src/status/services/status.rs:137–142`
- **Verification** · Compare rail and dashboard battery representations across power transitions.

**P35** · Investigate

Service cards use a fixed list limit even when less vertical space is available.

- **Source** · `packages/stilra-panel/main/src/dashboard/drawer/card.rs:101–114`, `packages/stilra-panel/main/src/dashboard/drawer/card/rows.rs:13–16`
- **Verification** · Compare actual viewport vs computed row capacity with small outputs and scroll.

**P36** · Investigate

Long notification action labels may crowd out later actions, including Reply.

- **Source** · `packages/stilra-panel/main/src/dashboard/details/notices.rs:115–168`, `packages/stilra-panel/main/tests/journeys/journey_notice_card.rs:85–131`
- **Verification** · Check long labels, reply reachability and keyboard actions.

**P37** · Investigate

Keyboard users may be unable to return to audio tabs after entering a device row.

- **Source** · `packages/stilra-panel/main/src/input/keyboard.rs:54–65`, `packages/stilra-panel/main/src/dashboard/details.rs:186–200`
- **Verification** · Exercise tab switching after focus moves to an audio device.

**P38** · Investigate

Matching cloned service row text during transitions can repeatedly scan the entire list.

- **Source** · `packages/stilra-panel/main/src/dashboard/details.rs:199–209`, `packages/stilra-panel/main/src/dashboard/details/departures.rs:125–153`
- **Verification** · Profile repeated row matching on rapid list updates and stable keys.

**P39** · Investigate

An older exit transition can remove the Clear all footer of a newly reopened notification list.

- **Source** · `packages/stilra-panel/main/src/dashboard/details/departures.rs:93–100`, `packages/stilra-panel/main/src/dashboard/drawer/card/presence.rs:80–84`
- **Verification** · Reopen notifications before exit completes and compare drawn footer to hit targets.

**P40** · Investigate

A zero-height Bluetooth trust row may stop wheel scrolling at an already paired entry.

- **Source** · `packages/stilra-panel/main/src/dashboard/details/rows.rs:229–280`, `packages/stilra-panel/main/src/dashboard/drawer/card/rows.rs:68–71`
- **Verification** · Scroll over a paired device with a zero-height Trust row and check the next visible entry.

**P41** · Investigate

Expanding a service row after scrolling can leave its editor outside the visible card.

- **Source** · `packages/stilra-panel/main/src/dashboard/drawer/card/window.rs:19–60`, `packages/stilra-panel/main/src/dashboard/details.rs:357–378`
- **Verification** · After scrolling expand first and last editable rows and recheck focus visibility.

### Previews and tray

**P42** · Investigate

Preview sizing may use unrotated output dimensions on portrait displays.

- **Source** · `packages/stilra-panel/main/src/rail/previews.rs:316–327`, `libs/protocol/wlclient/src/output.rs:80–93`
- **Verification** · Compare transformed output bounds through 90 and 270 degree rotation.

**P43** · Investigate

Enter can activate a keyboard-selected preview that has scrolled out of view.

- **Source** · `packages/stilra-panel/main/src/rail/previews/input.rs:87–99`, `packages/stilra-panel/main/src/rail/previews/peek.rs:14–29`
- **Verification** · Scroll the keyboard selection offscreen and verify which visible target Enter activates.

**P44** · Investigate

A preview reorder can update hover without changing the window shown by peek.

- **Source** · `packages/stilra-panel/main/src/rail/previews.rs:106–126`, `packages/stilra-panel/main/src/rail/previews/peek.rs:36–49`
- **Verification** · Compare pointer target and peek window after list removal and reorder.

**P45** · Investigate

A clock tooltip held open across midnight may keep the previous date.

- **Source** · `packages/stilra-panel/main/src/rail/app_tip.rs:121–154`, `packages/stilra-panel/main/src/status/clock.rs:27–34`
- **Verification** · Hold tooltip across midnight and date change.

**P46** · Investigate

Tray items accept keyboard focus but ordinary activation keys can leave them inert.

- **Source** · `packages/stilra-panel/main/src/input/keyboard.rs:251–291`, `packages/stilra-panel/main/src/input/rail.rs:215–270`
- **Verification** · Activate visible tray entry via keyboard and pointer.

**P47** · Investigate

Partial wheel movement can carry over between unrelated controls on the same display.

- **Source** · `packages/stilra-panel/main/src/render/screen.rs:40`, `packages/stilra-panel/main/src/input/rail.rs:103–110`
- **Verification** · Accumulate partial wheel deltas over separate controls and screens.

**P48** · Investigate

An open dock menu can retain stale window labels and action states after the window list changes.

- **Source** · `packages/stilra-panel/main/src/rail/app_menu.rs:130–222`, `packages/stilra-panel/main/src/rail/app_menu/input.rs:7–27`
- **Verification** · Observe menu selection and labels while windows change behind it.

**P49** · Investigate

Pin and Unpin can appear enabled but do nothing when no configuration path is available.

- **Source** · `packages/stilra-panel/main/src/config/mod.rs:55–69`, `libs/services/config/src/file.rs:134–167`
- **Verification** · Check pin state on missing config vs valid no-op write.

### Panel interactions

**P50** · Investigate

Drawer height can animate even with animations turned off.

- **Source** · `packages/stilra-panel/main/src/config/mod.rs:151–156`, `packages/stilra-panel/main/src/render/screen/rail.rs:108–111`
- **Verification** · Check drawer height transitions when animations disabled.

**P51** · Investigate

The final position of a detail slide may go unpainted when the transition stops.

- **Source** · `packages/stilra-panel/main/src/render/screen/rail.rs:104–117`, `packages/stilra-panel/main/src/dashboard/details/slide.rs:61–79`
- **Verification** · Compare last frame of slide to full settle and next idle tick.

**P52** · Investigate

An icon theme reload can bypass clock invalidation when the time format also changes.

- **Source** · `packages/stilra-panel/main/src/render/screen.rs:291–324`, `packages/stilra-panel/main/src/dashboard/paint/calendar.rs:64`
- **Verification** · Reload theme and unrelated rail settings in one change.

**P53** · Investigate

Fractional scaling can place launch animation pixels outside the rail’s damage bounds.

- **Source** · `packages/stilra-panel/main/src/rail/widgets.rs:124–128`, `packages/stilra-panel/main/src/rail/paint.rs:30–70`
- **Verification** · At 168/120 compare full and incremental launch pulses including x=18–19.

**P54** · Investigate

A drop immediately following pointer motion may commit the previously displayed dock position.

- **Source** · `packages/stilra-panel/main/src/rail/drop/protocol.rs:90–108`, `packages/stilra-panel/main/src/main.rs:101`
- **Verification** · Test release following last pointer motion without extra frame.

**P55** · Investigate

Releasing a drawer slider over the rail can leave the slider grabbed without a button held.

- **Source** · `packages/stilra-panel/main/src/input.rs:133–147`, `packages/stilra-panel/main/src/input/rail.rs:54–77`
- **Verification** · Check grab release outside slider then reenter without press.

**P56** · Investigate

Panel documentation leaves drag-to-reorder and menu-only unpinning ambiguous.

- **Source** · `docs/usage/panel.md:12`, `packages/stilra-panel/main/src/rail/rail_actions.rs:143–145`
- **Verification** · Compare supported drag operations with usage guide.

**P57** · Investigate

A delayed icon load may invalidate an old widget position after the rail changes.

- **Source** · `packages/stilra-panel/main/src/rail/icon_idle.rs:12–17`, `packages/stilra-panel/main/src/render/screen/rail.rs:205–239`
- **Verification** · Complete a deferred icon load while a dragged tile holds open a gap. Compare partial and full repainting.

### Panel details

**P58** · Investigate

Saved sharing entries can extend below the popover without a way to scroll to the last row.

- **Source** · `packages/stilra-panel/main/src/dashboard/live/popover.rs:91–216`, `packages/stilra-panel/main/src/dashboard/popup/state.rs:206–209`
- **Verification** · At 540 logical height test scrolling and last saved sharing entry.

**P59** · Investigate

A label equal to the English word Sharing can receive header decoration even when it names an application.

- **Source** · `packages/stilra-panel/main/src/dashboard/paint/live.rs:70–74`
- **Verification** · Render app named Sharing against localized header.

**P60** · Investigate

Keyboard focus on a saved sharing name can miss its tooltip because the button and text baselines differ.

- **Source** · `packages/stilra-panel/main/src/dashboard/paint/live.rs:109–131`, `packages/stilra-panel/main/src/dashboard/live/popover.rs:194–215`
- **Verification** · Compare pointer and keyboard tips at saved name baseline offset.

**P61** · Investigate

Fixed Super shortcut hints can disagree with the configured modifier.

- **Source** · `packages/stilra-panel/main/src/dashboard/paint/detail.rs:53–68`, `docs/usage/shortcuts.md:7–16`
- **Verification** · Confirm configurable shortcuts before inferring label drift.

**P62** · Investigate

A clock-on-press fixture hook has no obvious caller. Preserve the press-through-refresh behavior before considering removal.

- **Source** · `packages/stilra-panel/main/src/dashboard/live.rs:71`
- **Verification** · Trace direct and indirect callers. Test a clock refresh between press and release.

**P63** · Investigate

Returning from a network member detail can lose the previous list scroll position.

- **Source** · `packages/stilra-panel/main/src/zerotier/input.rs:203–243`, `packages/stilra-panel/main/src/zerotier/paint/members.rs:36–48`
- **Verification** · Verify list offset and focus after return from deep row.

**P64** · Investigate

An open peer menu can retain obsolete actions or copy an address that no longer belongs to the selected row.

- **Source** · `packages/stilra-panel/main/src/zerotier/input/menu.rs:78–90`, `packages/stilra-panel/main/src/zerotier/paint/menu.rs:8–19`
- **Verification** · Change address and reset eligibility while menu open.

**P65** · Investigate

Network dialogs can retain keyboard focus on an offscreen row after scrolling.

- **Source** · `packages/stilra-panel/main/src/zerotier/input/events.rs:74–81`, `packages/stilra-panel/main/src/zerotier/paint/peers.rs:46–64`
- **Verification** · Exercise long modal keyboard traversal and wheel with selection.

**P66** · Investigate

A submitted network form can clear its input even when a pending operation prevents the new command from running.

- **Source** · `packages/stilra-panel/main/src/zerotier/input/events.rs:192–205`, `packages/stilra-panel/main/src/zerotier.rs:49–55`
- **Verification** · Retain field on failed submission, test successful transition separately.

### Panel session

**P67** · Investigate

The panel may open on the wrong screen because Show uses local pointer or keyboard history instead of the compositor’s focused output.

- **Source** · `packages/stilra-panel/main/src/session/desktop/panel_events.rs:122–136`, `libs/protocol/protocols/xml/wm-panel-v1.xml:274–279`
- **Verification** · Compare compositor selected output with stale pointer and keyboard focus.

**P68** · Investigate

Seat removal and restoration may leave panel clipboard or dock dragging unavailable.

- **Source** · `packages/stilra-panel/main/src/session/protocol.rs:119–147`, `packages/stilra-panel/main/src/main.rs:46–47`
- **Verification** · Remove and restore seat, verify clipboard and dock drag access.

**P69** · Confirmed

Two panel child tests use incomplete exact names. Both filters selected zero cases despite returning success.

- **Source** · `packages/stilra-panel/main/src/session/desktop/launch/tests.rs:79–85`, `packages/stilra-panel/main/src/main.rs:10`
- **Verification** · Run --list --exact on each short and fully qualified name. Expect zero and one matching test respectively. See H17-01.

**P70** · Investigate

A theme change may invalidate application and tray artwork more than once per screen.

- **Source** · `packages/stilra-panel/main/src/main.rs:163–171`, `packages/stilra-panel/main/src/render/sync.rs:122–126`
- **Verification** · Count invalidations per screen for app and tray theme updates.

**P71** · Investigate

Brightness arrow keys can stall on coarse hardware because each step rounds back to the same level.

- **Source** · `packages/stilra-panel/main/src/input/keyboard.rs:66–74`, `packages/stilra-panel/main/src/dashboard/drawer/slider_keys.rs:23–55`
- **Verification** · Compare arrows and scroll from raw 1 on seven-step brightness hardware.

**P72** · Investigate

Rapid software brightness steps can reuse the same reported value and lose pending adjustments.

- **Source** · `packages/stilra-panel/main/src/status/services/actions.rs:80–90`, `packages/stilra-panel/main/src/dashboard/drawer/slider_keys.rs:28–35`
- **Verification** · Send two steps before software brightness callback and reconcile reported values.

**P73** · Investigate

The open application audio list may refresh twice for one desktop change.

- **Source** · `packages/stilra-panel/main/src/status/apps.rs:11–37`, `packages/stilra-panel/main/src/main.rs:107`
- **Verification** · Measure running list updates on structural desktop change with audio open.

### Application audio

**P74** · Investigate

A saved silent level can appear on the wrong visible instance of a shared application.

- **Source** · `packages/stilra-panel/media/src/apps.rs:253–275`, `packages/stilra-panel/media/src/apps/memory.rs:78–83`
- **Verification** · Show two instances of one application and check which owns the saved silent level.

**P75** · Investigate

Removing an audio stream while dragging can redirect a volume change to another stream.

- **Source** · `packages/stilra-panel/media/src/apps/rows.rs:82–108`, `packages/stilra-panel/main/src/dashboard/drawer/actions.rs:112–139`
- **Verification** · Remove first stream while dragging and ensure remaining stream is untouched.

**P76** · Investigate

Silent application entries can consume the list limit before an active stream is shown.

- **Source** · `packages/stilra-panel/media/src/apps/rows.rs:71–90`
- **Verification** · Check 64 silent and one active row, verify active priority and work scaling.

**P77** · Investigate

An older saved-volume response may clear a newer unsent adjustment.

- **Source** · `packages/stilra-panel/media/src/apps.rs:228–242`, `packages/stilra-panel/media/src/sound.rs:160–181`
- **Verification** · Delay older stored response until next unsent drag, preserve latest request.

**P78** · Investigate

The volume history writer limits entry count while the reader limits bytes, risking an incomplete UTF-8 record on reload.

- **Source** · `packages/stilra-panel/media/src/apps/memory.rs:97–145`
- **Verification** · Confirm name bounds and UTF-8 roundtrip at file cap.

### Panel services

**P79** · Investigate

Asynchronous service errors are retained without an identified panel feedback consumer.

- **Source** · `packages/stilra-panel/system/src/events.rs:13–46`, `packages/stilra-panel/system/src/lib.rs:183–188`
- **Verification** · Trace UI visibility and intended asynchronous error delivery.

**P80** · Investigate

Some service tests can return successfully without exercising assertions when a test bus is unavailable.

- **Source** · `packages/stilra-panel/system/src/alerts/tests.rs:110–112`, `packages/stilra-panel/system/src/bluetooth.rs:57–82`
- **Verification** · Distinguish unavailable test bus from exercised assertions across fixtures.

**P81** · Investigate

The service benchmark treats the first power fixture signal as readiness of both battery and login services.

- **Source** · `packages/stilra-panel/main/examples/panel-fixtures/power.rs:52–61`, `tools/bench/src/stress/services.rs:145–168`
- **Verification** · Delay one service, then the other. Require separate readiness and actual update delivery. See H33-02.

**P82** · Investigate

The power fixture fixes brightness at 100 levels and can leave battery warning state stale after charge changes.

- **Source** · `packages/stilra-panel/main/examples/panel-fixtures/main.rs:59–72`, `packages/stilra-panel/main/examples/panel-fixtures/power.rs:26–48`
- **Verification** · Compare warning after charge updates and adjustable fixture maximum with P71.

**P83** · Investigate

Network status coloring depends on an English display label rather than a semantic state.

- **Source** · `packages/stilra-panel/system/src/zerotier/parse.rs:56–80`, `packages/stilra-panel/main/src/zerotier/paint/detail.rs:22–24`
- **Verification** · Drive positive status ink from typed state across labels, group with P59.

**P84** · Investigate

Network name input and validation have separate character policies whose callers and coverage need reconciliation.

- **Source** · `packages/stilra-panel/system/src/zerotier/names.rs:43–55`, `packages/stilra-panel/main/src/zerotier/input/entry.rs:17–31`
- **Verification** · Confirm public callers and behavior parity for typed and accepted names.

### Wallpaper in applications

**P85** · Investigate

A per-display wallpaper setting of @default can inherit a shared path or interval instead of restoring the built-in value.

- **Source** · `docs/usage/configuration.md:36`, `packages/stilra-wallpaper/main/src/options.rs:155–163`
- **Verification** · Check default reset semantics against layering and actual configuration parser.

**P86** · Investigate

The wallpaper memory test can sample before the tested image appears because the existing backdrop passes its color check.

- **Source** · `packages/stilra-wallpaper/main/tests/journey_wallpaper/main.rs:290–317`, `packages/stilra-wallpaper/main/tests/journey_wallpaper/monitors.rs:80–93`
- **Verification** · Wait for a distinctive wallpaper frame before sampling memory. Include a run without the image.

### Seek in applications

**P87** · Investigate

Seek can retain the previous scroll animation after replacing the query and resetting selection.

- **Source** · `packages/stilra-launcher/main/src/model.rs:194–223`, `libs/facade/app/src/scroll_viewport/driver.rs:30–42`
- **Verification** · Clear prior animated scroll target on rapid query replacement.

**P88** · Investigate

Seek’s calculator test can pass on a separator or Copy hint even if the answer is absent or wrong.

- **Source** · `packages/stilra-launcher/main/tests/journey_placement.rs:86–93`, `packages/stilra-launcher/main/src/view.rs:177–220`
- **Verification** · Compare two equal-length answers inside numeral-only bounds, excluding the separator and Copy hint.

**P94** · Investigate

Seek may retry a pending activation against old rows when an interim result omits the selected path. Distinguish displacement from removal.

- **Source** · `packages/stilra-launcher/main/src/model.rs:239–250`, `packages/stilra-launcher/main/src/model/tests/displaced.rs:4–25`
- **Verification** · Exercise Seek’s update loop through interim and final snapshots with a pending activation. Compare SEARCH-01.

### Image viewer

**P89** · Investigate

Image navigation benchmarks and journeys can mistake completion of a request for display of the requested image.

- **Source** · `packages/stilra-image-viewer/main/benches/image_next.rs:38–56`, `libs/facade/app/src/image_view.rs:240`
- **Verification** · Confirm benchmark and journey visible image identity, not merely completion.

**P90** · Investigate

Opening a missing file inside the image viewer can fail without visible feedback.

- **Source** · `packages/stilra-image-viewer/main/src/main.rs:117–126`
- **Verification** · Compare deleted and unavailable file feedback through open.

### On-screen controls

**P91** · Investigate

Later input in a single event batch can overwrite a power-menu choice or cancellation.

- **Source** · `packages/stilra-osd/main/src/power/menu.rs:103–122`, `libs/facade/app/src/overlay/menu/input.rs:25–57`
- **Verification** · Check terminal outcome after multiple queued session actions.

**P92** · Investigate

A stationary pointer can hide keyboard focus in the power menu.

- **Source** · `packages/stilra-osd/main/src/power/paint.rs:27–38`, `libs/facade/app/src/overlay/menu/pointer.rs:61–102`
- **Verification** · Distinguish keyboard focus from hover on power menu.

**P93** · Investigate

The brightness overlay may step from an obsolete value after an external brightness change.

- **Source** · `packages/stilra-osd/main/src/brightness.rs:15–49`
- **Verification** · Change hardware brightness while OSD reused then step, compare observed and requested.

### Screenshot editor

**P95** · Investigate

Keyboard traversal can skip the screenshot editor’s width and color controls.

- **Source** · `packages/stilra-screenshot/editor/src/toolbar/context.rs:49–77`, `packages/stilra-screenshot/editor/src/toolbar.rs:314–317`
- **Verification** · Verify keyboard parity for selectable style width and color.

**P96** · Investigate

A shared toolbar focus index can activate a different command when the pointer crosses displays.

- **Source** · `packages/stilra-screenshot/editor/src/view.rs:42–62`, `packages/stilra-screenshot/editor/src/paint.rs:150–165`
- **Verification** · Compare per-output input focus and drawn focus when toolbar differs.

**P97** · Investigate

The screenshot toolbar can overlap its own options on narrow outputs.

- **Source** · `packages/stilra-screenshot/editor/src/toolbar.rs:115–139`
- **Verification** · Check minimum toolbar widths and actual overlap in narrow outputs.

**P98** · Investigate

Hit testing can miss painted highlighter edges and arrowheads.

- **Source** · `packages/stilra-screenshot/editor/src/annotations.rs:121–134`
- **Verification** · Select outer visible ink on thick highlights and arrowheads vs transparent neighbors.

**P99** · Investigate

Effects dragged to the image boundary may omit the last row or column of pixels.

- **Source** · `packages/stilra-screenshot/editor/src/selection.rs:43–54`, `packages/stilra-screenshot/editor/src/annotations.rs:196–201`
- **Verification** · Test rightmost and bottommost selected pixels on 100 square and fractional outputs.

**P100** · Investigate

Fractional scaling may give the exported crop different boundaries from the preview.

- **Source** · `packages/stilra-screenshot/editor/src/paint.rs:68–126`, `packages/stilra-screenshot/editor/src/raster.rs:38–43`
- **Verification** · Verify export and preview bounds at 1706 logical pixels and 2560 source.

**P101** · Investigate

Restarting a crop can discard existing annotations and their undo history even when the new crop is cancelled.

- **Source** · `packages/stilra-screenshot/editor/src/input/actions.rs:184–196`, `packages/stilra-screenshot/editor/src/input.rs:181–214`
- **Verification** · Verify crop restart cancellation retains prior annotation history.

**P102** · Investigate

Keyboard-only fullscreen capture can lose the focused display when no pointer target has been established.

- **Source** · `packages/stilra-screenshot/editor/src/input/actions.rs:11–16`, `packages/stilra-screenshot/editor/src/capture.rs:25–39`
- **Verification** · Check keyboard-only fullscreen with no recent pointer motion.

**P103** · Investigate

An unavailable display requested by name can silently fall back to another display during full-output capture.

- **Source** · `packages/stilra-screenshot/editor/src/topology.rs:63–72`, `packages/stilra-screenshot/editor/src/lib.rs:72–85`
- **Verification** · Compare unavailable requested output against omitted output, clarify fallback contract.

### Notifications

**P104** · Investigate

The collapsed notification stack can exceed its available height after adding More.

- **Source** · `packages/stilra-notifications/main/src/toast.rs:101–114`, `packages/stilra-notifications/main/src/input.rs:38–40`
- **Verification** · Confirm More button visibility and total bounds at constrained stack height.

**P105** · Investigate

The More control is clickable but can be unreachable from the keyboard.

- **Source** · `packages/stilra-notifications/main/src/toast.rs:219–226`, `packages/stilra-notifications/main/src/input.rs:59–83`
- **Verification** · Reach More by keyboard and activate it with Enter.

**P106** · Investigate

Expanding a group may leave later unrelated notifications expanded after the stack clears.

- **Source** · `packages/stilra-notifications/main/src/view/layout.rs:22–31`, `packages/stilra-notifications/main/src/view.rs:151–204`
- **Verification** · Reset visible count on dismissal and replacement of notification group.

**P107** · Investigate

Changing output scale may repaint notifications without recomputing layout.

- **Source** · `packages/stilra-notifications/main/src/view/layout.rs:11–20`, `packages/stilra-notifications/main/src/view/handlers.rs:35–39`
- **Verification** · Reflow after output scale change compared with first frame.

**P108** · Investigate

An arriving notification can intercept clicks before it becomes visible.

- **Source** · `packages/stilra-notifications/main/src/motion/mod.rs:89–103`, `packages/stilra-notifications/main/src/motion/tests.rs:114–125`
- **Verification** · Test rendered and actual hit targets during push transitions.

**P109** · Investigate

Overlapping translucent notifications can multiply each other’s opacity and erase visible content.

- **Source** · `packages/stilra-notifications/main/src/frame.rs:45–64`, `packages/stilra-notifications/main/src/stack_paint.rs:19–30`
- **Verification** · Compare retained and full fades across translucent overlapping notifications.

**P110** · Investigate

Notification animation can clone image data even on a sprite cache hit.

- **Source** · `packages/stilra-notifications/main/src/sprites.rs:177–198`, `libs/services/notifications/src/image.rs:4`
- **Verification** · Measure thumbnail and sprite copying on animation hit and miss paths.

**P111** · Investigate

Service events with no visible changes can trigger unnecessary notification layout and repainting.

- **Source** · `packages/stilra-notifications/main/src/service.rs:107–142`, `packages/stilra-notifications/main/src/main.rs:71–74`
- **Verification** · Compare redraw work for no-op writable events vs changed snapshots.

**P112** · Investigate

Legacy notification settings may ignore later overrides, and explicit files can reject documented @default values.

- **Source** · `packages/stilra-notifications/main/src/config.rs:47–49`, `packages/stilra-notifications/main/src/main.rs:47–48`
- **Verification** · Check legacy vs explicit last-wins and @default against P85 and shared config.

**P113** · Investigate

Pointer presence in transparent gaps may pause expiry for the entire notification stack.

- **Source** · `packages/stilra-notifications/main/src/input.rs:105–119`, `packages/stilra-notifications/main/src/view.rs:131–135`
- **Verification** · Compare gap, card and displaced pointer actions against intended expiry contract.

### Task Manager

**P114** · Investigate

Task Manager’s Retry can clear filters and resume sampling instead of requesting a retry with existing settings.

- **Source** · `packages/stilra-task-manager/main/src/paint/table.rs:168–190`, `packages/stilra-task-manager/main/src/input.rs:43–51`
- **Verification** · Check Retry and Clear filters preserve different state on failed sample.

**P115** · Investigate

The search caret can continue blinking after the Task Manager window loses keyboard focus.

- **Source** · `packages/stilra-task-manager/main/src/runtime/protocol/input.rs:113–122`, `packages/stilra-task-manager/main/src/runtime.rs:244–268`
- **Verification** · Verify caret and deadline on focus leave while search selected.

**P116** · Investigate

Editing a query during a held pointer press may change the row acted on at release.

- **Source** · `packages/stilra-task-manager/main/src/runtime.rs:159–180`, `packages/stilra-task-manager/main/src/input.rs:186–193`
- **Verification** · Edit query during held press and verify target remains stable.

**P117** · Investigate

A group tooltip can stay stale when the pointer moves between cells of the same row.

- **Source** · `packages/stilra-task-manager/main/src/runtime/protocol/input.rs:68–80`, `packages/stilra-task-manager/main/src/paint/table.rs:65–75`
- **Verification** · Verify tooltip label after moving within row between title and memory.

**P118** · Investigate

The icon theme test can mistake a later changed frame for the first visible result.

- **Source** · `packages/stilra-task-manager/main/tests/journeys/journey_icon_theme.rs:60–82`, `packages/stilra-task-manager/main/src/table/icons.rs:19–47`
- **Verification** · Inspect first visible row artwork independently of later changed frames.

**P119** · Investigate

Task names use Unicode-aware lowercase for search but ASCII-only folding for sorting.

- **Source** · `packages/stilra-task-manager/main/src/metrics/identity.rs:20–35`, `packages/stilra-task-manager/main/src/table.rs:30–45`
- **Verification** · Clarify Name order vs Unicode query normalization on accented case pairs.

**P120** · Investigate

A selected row may re-enter the viewport before its selection tint is visible.

- **Source** · `packages/stilra-task-manager/main/src/motion.rs:37–59`, `packages/stilra-task-manager/main/src/paint/table.rs:194–207`
- **Verification** · Scroll selected rows into viewport and verify first visible tint.

**P121** · Investigate

Selection animation can rescan expanded groups repeatedly even with a small visible table.

- **Source** · `packages/stilra-task-manager/main/src/motion.rs:37–59`, `packages/stilra-task-manager/main/src/table.rs:156–166`
- **Verification** · Profile many expanded groups with stable small viewport and active animation.

**P122** · Disproved

The suspected scrollbar fixture filtering issue is disproved. The journey explicitly selects the flat list before pausing.

- **Source** · `packages/stilra-task-manager/main/tests/journeys/journey_scrollbars.rs:46–65`
- **Evidence** · At `db55da06d`, the [scrollbar journey](../packages/stilra-task-manager/main/tests/journeys/journey_scrollbars.rs) selects the flat list at line 64, clicks pause at line 65 and waits for the paused sample at line 66. Keep this order.

**P123** · Investigate

A paused graph’s inspection marker can drift away from a stationary pointer after resize.

- **Source** · `packages/stilra-task-manager/main/src/runtime/protocol.rs:195–204`, `packages/stilra-task-manager/main/src/main.rs:172–193`
- **Verification** · Recompute paused graph inspection and marker after resize without pointer motion.

**P124** · Investigate

Different rounding precision can make the memory card show 16.3 GB used out of 16 GB total.

- **Source** · `packages/stilra-task-manager/main/src/metrics/system.rs:159–172`, `packages/stilra-task-manager/main/src/metrics.rs:236–246`
- **Verification** · Check used and total rounding with 16,000,000 kB total and 100,000 kB available.

**P125** · Investigate

Scrolling a copyable property beneath a stationary pointer can leave its hover feedback absent.

- **Source** · `packages/stilra-task-manager/main/src/popup.rs:77–94`, `packages/stilra-task-manager/main/src/layout.rs:160–173`
- **Verification** · Compare property tooltip target before and after scroll without pointer movement.

### Greeter in applications

**P126** · Investigate

A replacement monitor on the same connector may inherit the previous greeter wallpaper despite a changed display description.

- **Source** · `packages/stilra-greeter/main/src/view/backdrop.rs:94–105`, `libs/facade/lock-screen/src/wallpaper/config.rs:66–85`
- **Verification** · Replug with same connector and changed description, verify backdrop identity.

**P127** · Investigate

The greeter motion test may assume a fade even when artwork validly arrives before the first frame.

- **Source** · `packages/stilra-greeter/main/tests/journeys/journey_motion.rs:65–117`, `packages/stilra-greeter/main/src/view/backdrop.rs:190–218`
- **Verification** · Separate settled artwork readiness from animation time control.

**P128** · Investigate

Pointer-only users may be unable to choose a session beyond the first six entries.

- **Source** · `packages/stilra-greeter/main/src/choices.rs:81–138`, `libs/toolkit/ui/src/widgets/sign_in/layout.rs:3`
- **Verification** · Pointer reachability of seventh and later sessions at multiple scales.

**P129** · Investigate

Identical translated session names can make distinct desktop choices indistinguishable.

- **Source** · `libs/services/desktop/src/sessions.rs:20–38`, `packages/stilra-greeter/main/src/choices.rs:105–137`
- **Verification** · Distinguish sessions with identical translated names.

### Lock screen in applications

**P130** · Investigate

The lock screen’s settled failure color depends on an exact English message.

- **Source** · `packages/stilra-lock/main/src/app.rs:163–168`, `packages/stilra-lock/main/src/app/paint.rs:23–25`
- **Verification** · Use note state consistently across reduced motion and translated text, compare P59.

### Dialog layout

**P131** · Investigate

A details dialog can hide later rows without signaling that the list is incomplete.

- **Source** · `packages/stilra-polkit/main/src/view.rs:22–31`, `libs/services/polkit/src/authority.rs:61–78`
- **Verification** · Test ninth and later details with explicit overflow affordance and pointer and keyboard reachability.

**P132** · Investigate

Reserving a network form error can double the bottom margin while adding little space near the message.

- **Source** · `packages/stilra-polkit/main/src/network/view.rs:42–51`, `packages/stilra-polkit/main/src/view.rs:34–65`
- **Verification** · Compare reserved error gap across footer layouts while retaining wrapped and translated text.

### Window presentation

**P133** · Investigate

Moving focus between tiled windows can change the rounded outline of an unrelated floating window.

- **Source** · `packages/stilra-wm/main/src/input/pointer/follow.rs:113–140`, `packages/stilra-wm/main/src/render/outline.rs:172–183`
- **Verification** · Compare tiled hover focus vs full arrangement with third floating window and contextual marks, include visibility and backdrop.

**P134** · Investigate

Overlapping close animations of a remapped surface may share one snapshot texture and show the wrong image.

- **Source** · `packages/stilra-wm/main/src/state/lifecycle.rs:155–205`, `packages/stilra-wm/main/src/render/animation/hooks/close.rs:82–117`
- **Verification** · Remap same surface during previous close and verify independently retained pictures.

**P135** · Investigate

A translucent window can become more opaque when its closing animation starts.

- **Source** · `packages/stilra-wm/main/src/render/gpu/scene/draw.rs:97–102`, `packages/stilra-wm/main/src/render/animation/ghost.rs:48`
- **Verification** · Compare last live and first closing frame for configured opacity, animation and protocol factor combinations.

**P136** · Investigate

Closing during an animation can reset the window’s current position, size or opacity.

- **Source** · `packages/stilra-wm/main/src/render/animation/hooks/close.rs:12–22`, `packages/stilra-wm/main/src/render/animation/advance.rs:104–119`
- **Verification** · Freeze open or move midway and verify continuity through close for position, extent and opacity.

**P137** · Investigate

Peek can retain an elevated stacking order after the last covering window and then the owner disappear.

- **Source** · `packages/stilra-wm/main/src/render/animation/peek.rs:200–211`, `packages/stilra-wm/main/src/state/arrange.rs:272`
- **Verification** · Empty cover then owner removal must restore normal lifted order and damage.

**P138** · Investigate

An active peek may continue using its initial covering windows after stacking changes.

- **Source** · `packages/stilra-wm/main/src/render/animation/peek.rs:106–173`, `packages/stilra-wm/main/src/drag/float.rs:28`
- **Verification** · Retarget an active peek after move or raise, verify original covers.

**P139** · Investigate

Subsurfaces may receive different opacity or stacking from their parent during peek.

- **Source** · `packages/stilra-wm/main/src/render/animation/peek.rs:109–136`, `packages/stilra-wm/main/src/render/gpu/scene/draw.rs:60–102`
- **Verification** · Compare opacity and order for owner and cover subsurfaces during peek.

**P140** · Investigate

Preview zoom duplicates the centered scaling calculation used by ordinary transitions.

- **Source** · `packages/stilra-wm/main/src/render/animation/preview.rs:121–126`, `packages/stilra-wm/main/src/render/animation/path.rs:120–125`
- **Verification** · Compare centered zoom for minimum dimensions and odd rectangles.

**P141** · Investigate

While a resized client is late, newly exposed pixels can show the background despite the documented edge-padding behavior.

- **Source** · `packages/stilra-wm/main/src/render/pad.rs:1–22`, `packages/stilra-wm/main/src/render/animated.rs:83–95`
- **Verification** · Delay the resize acknowledgement and repeat with a smaller unacknowledged buffer. Verify edge pixels against the original retile test in 2a7daca0e.

**P142** · Investigate

Corner detection can scan source pixels for windows whose displayed size makes a corner probe unusable.

- **Source** · `packages/stilra-wm/main/src/render/corner_key.rs:189–211`, `packages/stilra-wm/main/src/render/outline.rs:42–56`
- **Verification** · Measure corner key cost where probe area too small or pixels unavailable.

**P143** · Investigate

Floating windows can retain outlines calculated at the previous output scale.

- **Source** · `packages/stilra-wm/main/src/state/surface_scale.rs:242–267`, `packages/stilra-wm/main/src/commit/scaled/rescale.rs:49–105`
- **Verification** · Check rounded radii on mixed-scale output movement and retained geometry.

**P144** · Investigate

The handle damage test describes an old stroke position and does not isolate a changing background behind fixed glass.

- **Source** · `packages/stilra-wm/main/tests/journeys_windows/journey_window_handle_damage.rs:3–16`, `packages/stilra-wm/main/src/render/outline.rs:232–241`
- **Verification** · Align test wording with actual handle band checks and restore independent P141 cases.

**P145** · Investigate

Overview can show different fullscreen window sets for visible and hidden workspaces.

- **Source** · `packages/stilra-wm/core/src/focus.rs:232–249`, `packages/stilra-wm/core/src/focus/fullscreen.rs:9–14`
- **Verification** · Compare fullscreen overview for active and hidden workspaces after focus changes.

**P146** · Investigate

A fixed overview exit hint can disagree with the actual shortcut and modifier release behavior.

- **Source** · `packages/stilra-wm/main/src/render/overview/input.rs:44–60`, `libs/toolkit/ui-core/src/widgets/workspace_overview.rs:160–169`
- **Verification** · Compare the exit hint with Mod+W and the key release that actually closes overview.

**P147** · Investigate

Overview thumbnail refresh can repeatedly scan surface trees even on updates with no visible change.

- **Source** · `packages/stilra-wm/main/src/render/overview/scene.rs:98–128`, `packages/stilra-wm/main/src/render/gpu/overview.rs:284–295`
- **Verification** · Profile nested windows and stable thumbnails across feedback-only updates.

### Display color

**P148** · Investigate

Two HDR brightness requests before the first frame can start easing from an unseen target. A pending ease may also override a later reload.

- **Source** · `packages/stilra-wm/main/src/render/brightness_white.rs:43–65`, `packages/stilra-wm/main/src/render/hdr_white.rs:173–185`
- **Verification** · Test repeated brightness commands, runtime override and reload before first frame and mid-transition.

**P149** · Investigate

An equal-nit transition from runtime to saved white can leave the reported source stale.

- **Source** · `packages/stilra-wm/main/src/render/output_color.rs:155–192`, `packages/stilra-wm/main/src/ctl/live.rs:129–136`
- **Verification** · Verify updated white source on equal-nit transition without rerender or ICC changes.

**P150** · Investigate

Comments still identify DDC as a white source and cite a 300-nit fallback where current code uses 200 nits.

- **Source** · `packages/stilra-wm/main/src/render/brightness_white.rs:3–10`, `packages/stilra-wm/main/src/backend/kms/draw/steps.rs:61–65`
- **Verification** · Compare HDR fallback constants, DDC eligibility and actual submitted metadata evidence.

**P151** · Investigate

Retuning multiple displays can leave the global software brightness slider reporting whichever display was processed last.

- **Source** · `packages/stilra-wm/main/src/render/color_control.rs:137–164`, `packages/stilra-wm/main/src/handlers/desktop/panel/color.rs:11–34`
- **Verification** · Bind a panel on mixed displays, toggle night light, then step brightness. Reverse the display order and compare.

**P152** · Investigate

A night light fade can overshoot temperatures that are not multiples of 25 K before settling.

- **Source** · `packages/stilra-wm/main/src/render/night_light/fade.rs:19–41`, `packages/stilra-wm/core/src/config/parser/night.rs:81–111`
- **Verification** · Sample intermediate Kelvin values for monotonicity and endpoint accuracy.

**P153** · Investigate

A monotonic night light deadline can drift from local time across suspend or a wall-clock correction.

- **Source** · `packages/stilra-wm/main/src/render/night_light.rs:66–100`, `libs/platform/sys/src/event/timer.rs:40`
- **Verification** · Simulate suspend and clock corrections across schedule boundaries.

**P154** · Investigate

After a changed SDR hardware correction is refused, one frame may combine the new shader with the old hardware lookup table.

- **Source** · `packages/stilra-wm/main/src/backend/kms/crtc_color.rs:48–96`, `packages/stilra-wm/main/src/render/sdr_hardware.rs:145–160`
- **Verification** · Reject a live update and compare the transition frame to a single software conversion.

**P155** · Investigate

A temperature update before the next flip can remove pending validation of a changed hardware color configuration.

- **Source** · `packages/stilra-wm/main/src/render/sdr_output.rs:82–89`, `packages/stilra-wm/main/src/render/output_color.rs:195–198`
- **Verification** · Change configuration then temperature and verify validation still runs.

**P156** · Investigate

A mixed headless SDR and HDR canvas can bind the SDR calibration grid during PQ encoding.

- **Source** · `packages/stilra-wm/main/src/render/gpu/color.rs:16–34`, `packages/stilra-wm/main/src/render/gpu/hdr.rs:209–217`
- **Verification** · Compare an ICC profile with a non-2.2 response on mixed and isolated outputs using separate SDR and PQ patches.

**P157** · Investigate

Per-display calibration cache entries can disagree with a shared GPU texture when displays use different profiles of the same dimensions.

- **Source** · `packages/stilra-wm/main/src/render/gpu/view.rs:39–49`, `packages/stilra-wm/main/src/render/gpu/color.rs:26–51`
- **Verification** · Alternate displays A, B and A using distinct profiles with equal grid dimensions. Compare each result with an isolated render.

**KMS-02** · Confirmed

Alias of L9. An XR30 fallback can read a mirror image after Vulkan has released it to the display owner.

- **Source** · `libs/platform/sys-vulkan/src/vk/output_encode.rs:109`, `libs/platform/sys-vulkan/src/vk/mirror.rs:136–179`, `L9`
- **Verification** · Trace command order after failed import or plane validation and compare with successful scanout.

## Infrastructure and checks

### HDR verification

**HDR-01** · Code evidence

The wide strip adds a separate link step. Preserve retained SDR, opacity and removal checks beyond x=4096 if grouped with vk_hdr_frame.

- **Source** · `libs/platform/sys-vulkan/tests/vk_hdr_ultrawide.rs:134`
- **Verification** · Compare binaries and build costs, preserve unique checks.

**HDR-02** · Code evidence

Pixel assertions discard mirror damage and could pass even if every small repair forced a full repaint.

- **Source** · `packages/stilra-wm/main/src/render/views/tests/hdr/interaction.rs:9`
- **Verification** · Mutation forcing full redraw must fail.

**HDR-03** · Code evidence · CI changes require owner approval

Renderer initialization errors can look like successful skips. CI omits these cases from mandatory GPU execution.

- **Source** · `packages/stilra-wm/main/src/render/views/tests/hdr/interaction.rs:44`, `.github/workflows/ci.yml:548`
- **Verification** · Inject an initialization failure on a working Vulkan host and require failure. Keep genuine unsupported-device skips visible.

**HDR-04** · Code evidence

The scaled HDR claim exceeds unscaled test coverage. Filtered and animated textures also have distinct eligibility rules.

- **Source** · `docs/development/development-log.md:55`, `packages/stilra-wm/main/src/render/hdr_surface/foreground.rs:18`
- **Verification** · Compare scaled and unscaled inputs including opaque ten-bit copy eligibility. Separate software output from display luminance.

### Command runner

**RUN-01** · Needs verification

Pruning by filename can unlink evidence still being written by a long-running command.

- **Source** · `tools/devtools/run/src/log.rs:18`
- **Verification** · Interleave held and completed commands, verify exit code and evidence.

**RUN-02** · Needs verification

A quiet diff with changes can report no differences. Arguments containing git or cargo can also be rewritten as commands.

- **Source** · `tools/devtools/run/src/report.rs:170`, `tools/devtools/run/src/kind.rs:62`
- **Verification** · Test exit 1 with empty output, literal git and cargo strings and actual wrappers.

**RUN-03** · Needs verification

Patch headers and the first diagnostic can exceed summary limits while the runner allocates the entire log.

- **Source** · `tools/devtools/run/src/diff.rs:106`, `tools/devtools/run/src/wrap.rs:76`
- **Verification** · Measure large patch and long multibyte diagnostics with bounded output.

**RUN-04** · Needs verification

Failure summaries miss the WM runner format and can merge identically named tests from different binaries.

- **Source** · `tools/devtools/run/src/testlog.rs:107`
- **Verification** · Exercise all three formats and separate binaries.

**RUN-05** · Needs verification

Startup waits have no deadline and killing direct children can leave descendants holding the queue.

- **Source** · `tools/devtools/run/tests/queue.rs:59`
- **Verification** · Bounded startup, failure cleanup, killed and concurrent holders.

**RUN-06** · Needs verification

Temporary directory helpers repeat across test targets. Preserve distinct Git and private queue setup if sharing them.

- **Source** · `tools/devtools/run/tests/cli.rs:3`, `tools/devtools/run/tests/queue.rs:4`
- **Verification** · Isolation checks, measurement and preserve distinct setup.

**RUN-07** · Needs verification

Quoted branch names break the JSON log. Fixed timing and coverage claims lack run evidence.

- **Source** · `bin/pre-review:87`
- **Verification** · Parse valid quoted branch and verify failure paths.

**RUN-08** · Investigate

Touching fetch timestamps has no known local reader. Check external freshness contracts and nested build inputs.

- **Source** · `bin/advisories:11`
- **Verification** · Check readers before removal and verify invalidation.

### Workspace tools

**H4-01** · Needs verification

Cleanup can cross a linked target directory. Pattern matching and failed enumeration can also select the wrong worktree.

- **Source** · `bin/prune:52`
- **Verification** · Use disposable linked directories and colliding branch names. Inject an enumeration failure and check that unrelated files survive.

**H4-02** · Needs verification

Concurrent runs share logs and incomplete or nonfinite measurements can produce a misleading verdict.

- **Source** · `tools/devtools/kit/src/slowest.rs:75`
- **Verification** · Two isolated concurrent runs and partial record tests, retain previous baseline on failure.

**H4-03** · Needs verification

Scratch synchronization loses some paths and mode changes. An already failing suite can make a mutation appear caught.

- **Source** · `tools/devtools/kit/src/mutate.rs:51`
- **Verification** · Exercise symlink boundaries, unusual filenames, mode and type changes, failing unmutated control.

**H4-04** · Needs verification

Change selection can miss new packages, dependency effects or renamed paths and duplicates Git parsing.

- **Source** · `tools/devtools/kit/src/changed.rs:26`
- **Verification** · Check both sides of renames, untracked package and journey, spaces and I/O errors.

**H4-05** · Needs verification

CPU selection assumes contiguous available cores and partial worker startup lacks cleanup.

- **Source** · `bin/measure:8`, `tools/devtools/kit/src/load.rs`
- **Verification** · Test sparse CPU affinity, explicit overrides and cleanup after partial startup.

### Host tools

**H5-01** · Policy review · owner approval required

Bootstrap relies on documented Cachix HTTPS trust when Nix is absent. Stronger publisher checks are a policy choice.

- **Source** · `tools/scripts/dev/lib/tool-fetch:16`
- **Verification** · Review documented trust roots, offline verified and invalid candidate controls only.

**H5-02** · Investigate · owner approval required

Modification times miss removed sources, workspace settings and edits during rebuilds, allowing stale tools to run.

- **Source** · `tools/scripts/dev/lib/tool-run:40`
- **Verification** · Deleted module, workspace settings, failed git status and edits between start and replacement.

**H5-03** · Needs verification

Evaluating empty output from a failed environment generator can report successful setup.

- **Source** · `tools/scripts/dev/cloud-env:4`
- **Verification** · Check sourced and child command status with failed local generator.

**H5-04** · Needs verification

A cached linker can outlive a PATH change and flattened arguments can misidentify the output.

- **Source** · `tools/scripts/dev/mold-linker:8`
- **Verification** · Change available linker and inspect precise output flag, preserve cache isolation.

**H5-05** · Investigate · owner approval required

Log errors can bypass child cleanup. Concurrent phases share output paths and can lose diagnostics.

- **Source** · `tools/scripts/dev/lib/run.rs:124`
- **Verification** · Test failed sink, closed mirror, same-name phases and preserve actual status.

### Launcher

**H6-01** · Investigate

Warm validation omits the requested tool identity and may miss changes behind a configured linker.

- **Source** · `tools/launcher/src/inputs.rs:119`
- **Verification** · Check exchanged stamps and linker script changes, preserve explicit routes.

**H6-02** · Investigate

Repeated scans of pending files and existing JSON keys may dominate cold startup on large inputs.

- **Source** · `tools/launcher/src/inventory.rs:44`, `tools/launcher/src/json_parse.rs:204`
- **Verification** · Measure cold, warm and zero-change costs with stable ordering.

**H6-03** · Needs verification

The accepted hot tool name has no matching workspace package or caller.

- **Source** · `tools/launcher/src/inputs.rs:1`
- **Verification** · Check CLI names and dispatch consumers.

**H6-04** · Investigate · owner approval required

Image and report readers accept unchecked checksums or ambiguous values. Inflation limits apply late.

- **Source** · `tools/common/src/zlib.rs:20`, `tools/common/src/json.rs:36`
- **Verification** · Validate PNG checksums, bounded output, unambiguous reported values and distinct JSON consumers.

**H6-05** · Verified for the catalog measured at `6a47d983c`

After `95fe386d0` synchronized Files operation completion and Escape, three paired runs each passed the same 362 cases on both sides, with zero skips. All six result sets match the 362 unique names in [journeys.times](../tools/devtools/kit/journeys.times). `2bdd2b15c` added the nine missing timings and kept existing entries. The original 353-case count belongs to an earlier inventory.

At the original snapshot, only 336 of 353 locally listed journey cases had recorded timings, limiting scheduling evidence.

- **Source** · `tools/devtools/kit/journeys.times`
- **Verification** · Check the 17 missing names against the pinned runtime and collect only actual completed timings.

**H6-06** · Targets retained after feature checks

The [nextest inventory](development/checks.md) at `395f0ea57` listed 6,256 tests in 291 suites with `stilra-sys/test-switches`. Seven product binaries and ten libraries stayed empty with all features and without defaults. Keep target discovery and compilation coverage. An empty suite supplies no passing evidence for cache reuse.

Twelve compiled test harnesses listed no tests under the sampled configuration. Check other feature sets before consolidation.

- **Source** · `Cargo.toml`
- **Verification** · Trace cfg variants, integration callers and build obligations before judging removal.

### Session startup

**H7-01** · Needs verification

Readiness waits can hold the control lock indefinitely and an unreadable process or failed signal can resemble termination.

- **Source** · `tools/launch/src/session.rs:120`, `tools/launch/src/session/process.rs:18`
- **Verification** · Bounded startup, failed handoffs, failed termination and process identity checks.

**H7-02** · Investigate

Two executable lookups choose the first regular file even if it cannot run.

- **Source** · `tools/launch/src/session/process.rs:51`, `tools/launch/src/sandbox_env.rs:36`
- **Verification** · Compare command search, non-executable and missing candidates.

**H7-03** · Investigate · owner approval required

The shell invokes target seeding but the configured checkout-relative linker prevents stamp updates. Donor cleanup errors may also be lost.

- **Source** · `flake.nix:95`, `tools/launch/src/seed.rs:229`
- **Verification** · Trace supported configs, failed donor cleanup and partial copies.

**H7-04** · Needs verification

A missing runtime value can be interpreted as a command and unresolved relative paths can enter the sandbox.

- **Source** · `tools/launch/src/sandbox.rs:78`, `tools/launch/src/host.rs:40`
- **Verification** · Try a missing option value and a new relative target in an isolated directory.

**H7-05** · Needs verification

Marker checks can accept partial shared configuration and cleanup can remove a preexisting scratch path.

- **Source** · `tools/launch/src/nix_prep.rs:76`, `tools/launch/src/nix_prep_store.rs:52`
- **Verification** · Concurrent checkouts and interrupted writes, keep unrelated scratch intact.

### Test caching

**H8-01** · Investigate · owner approval required

Workspace globs and automatically discovered targets can change without invalidating Cargo metadata.

- **Source** · `tools/common/src/cargo.rs:46`
- **Verification** · Check new tests, deleted targets, glob members, target-dir changes and config.

**H8-02** · Investigate · owner approval required

Files names retired flow artifacts. Actual portal, wallpaper, external tools and environment inputs can change without invalidating passes.

- **Source** · `packages/stilra-files/main/Cargo.toml:28`, `packages/stilra-files/main/tests/journeys/portal_lifetime.rs:38`, `L43`
- **Verification** · Trace current profile selection and prebuild ordering, check stale executable replacement.

**H8-03** · Investigate · owner approval required

A missing suite inventory can become an empty successful test plan.

- **Source** · `tools/dev/src/ops/test_cache.rs:58`
- **Verification** · Check no suites against legitimate empty partition, preserve failure semantics.

**H8-04** · Investigate · owner approval required

Metadata-only stamps, interrupted memo writes and hidden read failures can reuse stale passes.

- **Source** · `tools/dev/src/ops/test_cache.rs:107`
- **Verification** · Verify unreadable, incomplete and stale inputs cause conservative misses.

**H8-05** · Investigate · owner approval required

The wrapper consumes options after the argument separator and can reorder filters or their values.

- **Source** · `tools/dev/src/ops/test_crates.rs:21`
- **Verification** · Exercise nested test arguments and filter combinations.

**H8-06** · Investigate · owner approval required

Read failures and narrow documentation detection can omit doctests from targeted runs.

- **Source** · `tools/common/src/scan.rs:61`, `tools/dev/src/ops/test_crates.rs:43`
- **Verification** · Compare complete vs targeted listings including block docs, embedded examples and read errors.

**H8-07** · Needs verification

The lexer mishandles nested comments and compares its fast path against a fallback with shared assumptions.

- **Source** · `tools/common/src/rustlex.rs:153`
- **Verification** · Golden reference with nested comments, strings and non-ASCII text.

**H8-08** · Needs verification

A failed pin may retain descriptors and block a retry in the same process. Check fixture cleanup ownership too.

- **Source** · `tools/common/src/slot.rs:145`
- **Verification** · Check same-process retry after pin failure and isolated cleanup.

### Continuous integration

**H9-01** · Investigate · owner approval required

A successful log writer can mask a failed upstream check in a pipeline.

- **Source** · `.github/workflows/upstream-drift.yml:46`
- **Verification** · Fixture failing producer and successful log writer, ensure expected failure.

**H9-02** · Investigate · owner approval required

A nonexact build cache restore can supply an old launch executable to dependent jobs.

- **Source** · `.github/workflows/ci.yml:369`, `.github/actions/setup/action.yml:120`
- **Verification** · Verify current revision and target, require current artifact before install.

**H9-03** · Investigate · owner approval required

Restored logs and colliding filenames can mix measurements across revisions or discard a job.

- **Source** · `.github/actions/setup/action.yml:120`, `tools/dev/src/checks/ci_summary.rs`
- **Verification** · Per-run outputs, no attribution to other revisions, retain all jobs.

**H9-04** · Investigate · owner approval required

Index-based timestamps miss unstaged edits and a failed baseline comparison can select documentation checks alone.

- **Source** · `tools/dev/src/checks/stamp_sources.rs:21`, `.github/workflows/ci.yml:42`
- **Verification** · Compare staged and unstaged files, baseline failures and renamed paths.

**H9-05** · Investigate · owner approval required

Setup repeats across workflows while some compiled workspace tests lack an explicit execution stage.

- **Source** · `.github/workflows/fast.yml:23`, `.github/workflows/ci.yml:390`
- **Verification** · Trace actual commands and compare against workspace binary inventory.

**H9-06** · Investigate · owner approval required

A stale log or an absent rerun can be mistaken for a clean attempt.

- **Source** · `.github/workflows/flaky-tests.yml:66`
- **Verification** · Check completed run identity, selected names and missing results.

**H9-07** · Investigate · owner approval required

Cache publication settings apply workflow-wide despite narrower writer eligibility.

- **Source** · `.github/workflows/ci.yml:19`, `.github/workflows/flaky-tests.yml:17`
- **Verification** · Review authorized publishing steps and preserve existing access policy.

### Packaging

**H10-01** · Needs verification

The release recipe selects 24 packages against 20 Nix products. Confirm intended developer tool exclusions.

- **Source** · `.justfile:9`, `nix/packages.nix:38`
- **Verification** · Compare intended --bins output and supported developer tools, verify fixture stand-ins excluded from published package.

**H10-02** · Needs verification

Unquoted variadic arguments can split paths across recipe parameters.

- **Source** · `.justfile:107`
- **Verification** · Probe literal paths with spaces and brackets using echo stand-in.

**H10-03** · Investigate

Source filtering falls back to the full workspace for links or external targets, potentially rebuilding products in the dependency layer.

- **Source** · `nix/lib/component-source.nix:115`
- **Verification** · Verify Nix symlink/external target fallback and build output identity in supported environment.

**H10-04** · Investigate

Package metadata links the license but notice inclusion in distributed artifacts needs confirmation.

- **Source** · `LICENSE.md:19`, `nix/packages.nix:3`
- **Verification** · Trace downstream artifacts and shipped notices before recommending changes.

**H10-05** · Needs verification

Menu lists bypass the single-line check applied to scalar values and other menu inputs.

- **Source** · `nix/lib/serialize.nix:33`
- **Verification** · Compare list and scalar serialization against configuration grammar.

**H10-06** · Investigate

The module check claims comprehensive coverage while leaving optional module paths disabled.

- **Source** · `nix/checks/toplevel-check.nix:1`
- **Verification** · Find other enabled module checks and intended coverage.

**H10-07** · Investigate · owner approval required

The share VM is evaluated but its driver has no tracked CI run.

- **Source** · `flake.nix:156`, `.github/workflows/ci.yml:912`
- **Verification** · Confirm required CI coverage and independent driver support.

**H10-08** · Needs verification

Comparing combined checksums cannot show that only the intended monitor changed.

- **Source** · `nix/tests/desktop-monitors.nix:91`
- **Verification** · Compare one changed, both changed and absent reads separately.

### Developer guidance

**H11-01** · Investigate · owner approval required

The map omits the WM journey and support fixtures crates. A developer route still names a removed path.

- **Source** · `docs/reference/source-map.md:6`
- **Verification** · Reconcile tree, route keys and existing coverage checks.

**H11-02** · Needs verification

The local check recipes and documented module coverage exceed what staging actually invokes.

- **Source** · `docs/development/checks.md:3`
- **Verification** · Compare CI stages and Nix module options against each documented recipe.

**H11-03** · Investigate

The VM recipe exports selected cases but the session script runs its fixed sequence.

- **Source** · `.justfile:188`, `nix/tests/session.nix`
- **Verification** · Verify intended contract and ordered scenario dependencies before interface change.

### Directory importer

**H12-01** · Investigate

Repeated vector searches for canonical addresses can make large directory exports quadratic.

- **Source** · `tools/zerotier-import/src/directory.rs:137`
- **Verification** · Profile ordered duplicates and byte boundary, preserve intentionally different parsing semantics.

**H12-02** · Needs verification

The package describes a rootless unit while the configured service normally runs as root.

- **Source** · `tools/zerotier-import/Cargo.toml:7`, `nix/modules/zerotier-members.nix:57`
- **Verification** · Verify documentation only against Nix and deployment contract.

**H12-03** · Investigate

A fatal write aborts the export, potentially leaving later networks with stale snapshots.

- **Source** · `tools/zerotier-import/src/export.rs:105`
- **Verification** · Test two-network fixture against intended failure policy and consumer expiry.

### VM evidence

**H13-01** · Needs verification

Read failures and the last unterminated log entry can escape the error scan.

- **Source** · `tools/vmtest/src/guard.rs:107`
- **Verification** · Test final scan vs live partial line, include relay timeout.

**H13-02** · Investigate

Diagnostic collection is unbounded and inherited pipes can outlive the direct child.

- **Source** · `tools/vmtest/src/proc.rs:23`
- **Verification** · Check child and reader lifetime, large capture peak and normal head-based calls.

**H13-03** · Investigate

The problems report can hide unreadable logs and repeatedly parses rows during sorting.

- **Source** · `tools/vmtest/src/problems.rs:32`
- **Verification** · Verify users, malformed levels, missing logs and sort stability before profiling.

**H13-04** · Needs verification

Fractional run numbers and missing evidence can be interpreted as valid stress observations.

- **Source** · `tools/vmtest/src/stress/timing.rs:71`
- **Verification** · Test fractional run number, empty selection, missing vs null memory values.

**H13-05** · Needs verification

A run may borrow captures from its batch and directory scan errors can omit failed inputs.

- **Source** · `tools/vmtest/src/stress/verify.rs:22`
- **Verification** · Check swapped captures through real consumer while preserving byte comparisons.

### Repository checks

**H14-01** · Investigate · owner approval required

Prefix matching extends single-file exceptions to lookalikes. Check missing inputs when retiring potentially unused wallpaper fixtures.

- **Source** · `tools/dev/src/checks/guards/files.rs:44`
- **Verification** · Pair with FIXTURE-01, compare exact file, directory and absent input, confirm intended product set.

**H14-02** · Investigate · owner approval required

Filename filters and struct update syntax can hide real journey declarations.

- **Source** · `tools/dev/src/checks/guards/risk.rs:62`
- **Verification** · Compare effective catalog records with file scan including struct updates, inherited values and macro cases.

**H14-03** · Investigate · owner approval required

A failing policy command can look successful if it also emits a warning or ignored diagnostic.

- **Source** · `tools/dev/src/harden/advisories.rs:108`
- **Verification** · Check offline fake failures and valid ignored cases, preserve existing advisory policy.

**H14-04** · Investigate · owner approval required

Text checks can admit duplicate keys that a TOML reader rejects.

- **Source** · `tools/dev/src/checks/techniques.rs:24`
- **Verification** · Compare checker verdict to actual TOML parse and historical formats.

**H15-01** · Investigate · owner approval required

Selectors disagree on dependency reach and can assign the first journey path list to every case in a file.

- **Source** · `tools/dev/src/ops/affected.rs:32`, `tools/dev/src/checks/scope.rs:82`
- **Verification** · Check intentional direct/transitive differences, path ownership per case and binary.

**H15-02** · Investigate · owner approval required

Release scanning can miss untracked or spaced paths and silently ignore search errors.

- **Source** · `tools/dev/src/checks/switches.rs:58`
- **Verification** · Check missing or unreadable binary, empty selection and declared shipped crate set against real metadata.

**H15-03** · Investigate · owner approval required

The every-library claim excludes package libraries outside the libs tree.

- **Source** · `tools/dev/src/checks/cargo_runs.rs:76`
- **Verification** · Verify standalone libraries with independent default features.

**H15-04** · Investigate · owner approval required

Unreadable sources may vanish from checks and the documented executable digest needs comparison with actual cache keys.

- **Source** · `tools/dev/src/checks/crates_scan.rs:159`, `tools/dev/src/memo.rs:109`
- **Verification** · Check unreadable paths, missing entries and changed tool binaries independently.

### Quality gates

**H16-01** · Investigate · owner approval required

The uncached gate may still reuse a nested test pass.

- **Source** · `tools/dev/src/ops/gate.rs:90`
- **Verification** · Seed a Files cache hit and verify that the full gate executes the test.

**H16-02** · Investigate · owner approval required

Discarded worker join errors can remove an entire failed stage or result batch.

- **Source** · `tools/dev/src/ops/gate.rs:150`, `tools/dev/src/checks/health.rs:19`, `tools/dev/src/checks/perf_run.rs:90`
- **Verification** · Ensure panic and child failure each retain a failed stage plus independent results.

**H16-03** · Investigate · owner approval required

Changes to default wallpaper configuration can bypass affected session selection.

- **Source** · `tools/dev/src/ops/gate.rs:22`, `tools/dev/src/ops/scope.rs:40`
- **Verification** · Exercise wallpaper default change with affected and boot selection.

**H16-04** · Investigate · owner approval required

Weak validation can accept truncated cache entries and skip requested artifact production.

- **Source** · `tools/dev/src/ops/gate_cache.rs:123`
- **Verification** · Check truncated entry, multiple tools and output requests on warm hit.

**H16-05** · Investigate · owner approval required

Discarded command streams or failed artifact updates can leave little evidence of a failed gate.

- **Source** · `tools/dev/src/ops/check_gate.rs:74`
- **Verification** · Check two streams, failing copy and stage summary with retained prior proof.

**H16-06** · Investigate · owner approval required

Tree-only reuse and shared verdict paths can mix distinct toolchains or review bases.

- **Source** · `tools/dev/src/ops/verdict.rs:74`, `tools/dev/src/ops/verdict_base.rs:12`
- **Verification** · Test fresh worktrees and different toolchain after unchanged tree, compare local review base.

**H17-01** · Investigate · owner approval required

Short suffixes and package-wide name sets can satisfy checks with a test from another binary.

- **Source** · `tools/dev/src/checks/test_list/sources.rs:160`
- **Verification** · Check duplicated names across binaries and packages, stale catalog after interrupted run.

**H17-02** · Investigate · owner approval required

Ignored-only and interpolated arguments can be modeled as a broader CI selection than actually runs.

- **Source** · `tools/dev/src/checks/test_list/ci_filters/command.rs:18`
- **Verification** · Check ignored-only and interpolated arguments against actual selection.

**H17-03** · Investigate · owner approval required

A missing first_mismatch field can be accepted as an explicit null in pixel evidence.

- **Source** · `tools/dev/src/checks/wm_pixels/evidence.rs`
- **Verification** · Test removal of required field while retaining independent dimensions, CRC and pixel checks.

**H18-01** · Investigate · owner approval required

Unreadable members and changed resources outside member directories can escape graph comparison.

- **Source** · `tools/dev/src/checks/package_source/graphs.rs:55`
- **Verification** · Check changed nonmember resource, missing input and distinguish identity-only report.

### Static analysis

**H19-01** · Investigate · owner approval required

Twenty-four exceptions refer to six absent WM test support paths.

- **Source** · `tools/scripts/checks/baselines/quality-baseline:26`
- **Verification** · Verify relocation and intended surviving checks before changing baseline.

**H19-02** · Investigate · owner approval required

Compound configuration predicates can misclassify production code as test-only. Check documentation reads separately.

- **Source** · `tools/dev/src/checks/structure/source.rs:188`
- **Verification** · Use mixed feature and test conditions and inject documentation read failures.

**H19-03** · Investigate · owner approval required

Source-only enumeration and equal read errors can let missing or orphaned shader pairs pass.

- **Source** · `tools/dev/src/checks/shaders.rs:11`
- **Verification** · Test empty, orphan and failed reads against valid pairs.

**H20-01** · Investigate · owner approval required

Tracked-only matching can miss new sources and report success on empty optimization selection.

- **Source** · `tools/dev/src/checks/opt_verify/scope.rs:35`
- **Verification** · Compare edited and added sources against selected runs, preserve failed command status.

**H20-02** · Investigate · owner approval required

Stopping at the first test declaration exempts later production functions from performance rules.

- **Source** · `tools/dev/src/checks/perf_scan.rs:299`
- **Verification** · Check production functions below test declarations and worker failure via H16-02.

### Developer measurements

**H21-01** · Investigate · owner approval required

Unconditional backup restoration can overwrite concurrent edits to the live source tree.

- **Source** · `tools/dev/src/speed/guard.rs:12`
- **Verification** · Only disposable isolated fixtures, include concurrent edit and interrupted recovery.

**H21-02** · Investigate · owner approval required

Session timing uses retired commands and performs cleanup on potentially shared build output.

- **Source** · `tools/dev/src/speed/session.rs:30`
- **Verification** · Check current equivalents and isolated targets before measuring.

**H21-03** · Investigate · owner approval required

Text matching can mistake a commented signature for a live declaration.

- **Source** · `tools/dev/src/checks/span_map.rs:93`
- **Verification** · Compare live declaration against removed body with commented signature.

**H22-01** · Investigate · owner approval required

An unreadable prior ledger or malformed new rows can cause partial publication and loss of history.

- **Source** · `tools/dev/src/harden/ledger.rs:41`
- **Verification** · Check retained prior file on parse and write failures.

**H22-02** · Investigate · owner approval required

A misspelled check option can write generated tables and malformed source rows may be omitted.

- **Source** · `tools/dev/src/tables/mod.rs:27`
- **Verification** · Verify check-only behavior and unchanged output on invalid or empty input.

### Developer environment

**H23-01** · Investigate · owner approval required

Session cache keys are produced without a matching restore step in the current workflow.

- **Source** · `tools/dev/src/session/cache.rs:55`, `.github/workflows/ci.yml:977`
- **Verification** · Trace external consumers before changing documented support.

**H23-02** · Investigate · owner approval required

Unbounded producer buffering can exceed retained output limits. Check waits under sustained output.

- **Source** · `tools/dev/src/session/refs.rs:55`
- **Verification** · Measure local output pressure and timeout using stand-ins, preserve source selection.

**H24-01** · Investigate · owner approval required

Caching the complete sourced environment can persist unrelated inherited settings.

- **Source** · `tools/dev/src/scripts/dev_cache.rs:19`
- **Verification** · Confirm intentional cache boundaries and minimal input set with synthetic data only.

**H24-02** · Investigate · owner approval required

Different binary edits can share the same Files runtime key. A failed rebuild may also displace the prior link.

- **Source** · `tools/dev/src/scripts/nix_out.rs:30`
- **Verification** · Compare two same-path binary changes and preserve earlier link after failed build.

**H24-03** · Investigate · owner approval required

Timestamp shortcuts and unchecked digest output can mark changed files as formatted.

- **Source** · `tools/dev/src/scripts/fmt_check.rs:89`
- **Verification** · Exercise equal-size content changes, incomplete writer output and independent logs.

**H25-01** · Investigate · owner approval required

Wide selection emits a recipe invocation without required arguments and can omit intended checks.

- **Source** · `tools/dev/src/ops/affected.rs:158`, `.justfile:40`
- **Verification** · Compare new and deleted paths across shared selection, prepush and H20-01.

**H25-02** · Investigate · owner approval required

A generic nightly or stale preparation marker may satisfy checks for a specific setup.

- **Source** · `tools/dev/src/scripts/doctor.rs:165`
- **Verification** · Compare selected version and available prerequisites before and after removal in fixture.

**H25-03** · Investigate · owner approval required

A linked checkout can retain obsolete shallow state. Review hook preservation during setup as well.

- **Source** · `tools/dev/src/scripts/shallow_share.rs:25`
- **Verification** · Verify unshallow and local hook extension in disposable test directories only.

### Test infrastructure

**H26-01** · Investigate

Separate launcher test processes may each rebuild the developer tool despite process-local caching.

- **Source** · `tools/launch/tests/dev_environment/support.rs:108`
- **Verification** · Measure invocations, test count, build and execution before grouping, preserve process isolation.

**H26-02** · Investigate

Reader joins can block after the direct child exits and the process deadline stops applying.

- **Source** · `tools/launch/tests/launch_case/mod.rs:67`
- **Verification** · Trace deadline through child and reader cleanup with H13-02 and H31-01.

**H27-01** · Investigate

Partial timing sets can replace prior records when some samples fail to parse.

- **Source** · `tools/devtools/kit/src/slowest.rs:226`
- **Verification** · Verify parse failure, incomplete journey and previous record retention with H6-05.

### Benchmark isolation

**H29-01** · Investigate

Concurrent comparisons can reuse, clean or edit the same revision trees and interfere with recovery.

- **Source** · `tools/bench/src/compile/mod.rs:140`, `tools/bench/src/micro/tree.rs:59`
- **Verification** · No shared runs, test isolated lanes and cancellation without resetting user work.

**H29-02** · Investigate

A touched package outside the selected build closure can turn an incremental comparison into a no-op.

- **Source** · `tools/bench/src/compile/mod.rs:140`
- **Verification** · Compare selected package closure with touched source, matched explicit profiles and jobs.

**H30-01** · Investigate

The cached baseline omits compiler settings and optional overlays that affect measured code.

- **Source** · `tools/bench/src/micro/cache.rs:12`
- **Verification** · Confirm clean vs cached behavior under changed flags and input tree.

**H30-02** · Investigate

Missing comparison arms can reach quantile indexing as empty vectors or leave unmatched observations.

- **Source** · `tools/bench/src/micro/measure.rs:147`
- **Verification** · Exercise empty, malformed and unpaired outputs before report statistics.

**H31-01** · Investigate

Collector waits and fixture reads can block teardown indefinitely.

- **Source** · `tools/bench/src/collector.rs:44`
- **Verification** · Check deadlines on blocked output, exit and owner cleanup with H26-02.

**H31-02** · Investigate

Sampling only surviving threads and defaulting failed reads to zero can undercount context switches.

- **Source** · `tools/bench/src/proc.rs:23`
- **Verification** · Track task turnover and incomplete samples independently from CPU ticks.

### Stress evidence

**H32-01** · Investigate

Recipe build selection differs from expanded workload options and can omit a required client.

- **Source** · `.justfile:265`, `tools/bench/src/stress/options.rs:109`
- **Verification** · Check cold build targets against quick, no-fit and service permutations.

**H32-02** · Investigate

Malformed scores and reports can become null values in a partially published ledger.

- **Source** · `tools/bench/src/ledger/collect.rs:99`
- **Verification** · Compare malformed and missing inputs while retaining the prior ledger. See H22-01.

**H33-01** · Investigate

Instruction counters are written under the run root but read under each phase.

- **Source** · `tools/bench/src/stress/instructions.rs:47`, `tools/bench/src/stress/phase.rs`
- **Verification** · Trace producer and consumer paths with multi-phase fixture.

**H33-02** · Investigate

Two services share a readiness label. Missing windows, placement or traces can leave an apparently successful run.

- **Source** · `tools/bench/src/stress/services.rs:145`, `tools/bench/src/stress/phase.rs:245`
- **Verification** · Check P81 and preserve incomplete placement or trace status across reports.

**H34-01** · Needs verification

A skipped hardware journey can return success with zero duration and an empty capture directory.

- **Source** · `tools/bench/src/stress/journey.rs:68`, `tools/bench/src/stress_ref/run.rs:82`
- **Verification** · Test skipped workload through reference runner with missing metrics and real success control.

**H34-02** · Investigate

Mapping a tagged HDR buffer and observing callbacks cannot establish presentation or output luminance.

- **Source** · `tools/bench/src/stress/journey/scenes.rs:74`, `packages/stilra-wm/bench/src/dmabuf.rs:166`
- **Verification** · Check mapped, presented and measured color evidence independently.

**H35-01** · Investigate

All failed startup measurements can count as skips and errors after launch can leave clients running.

- **Source** · `tools/bench/src/stress/startup.rs:145`
- **Verification** · Check spawn failure, failed measurement after launch and cleanup in reused session.

**H35-02** · Investigate

Startup figures mix compositor and client CPU windows and substitute zero for missing observations.

- **Source** · `tools/bench/src/stress/startup/apps.rs:187`
- **Verification** · Separate client from WM totals and unknown from zero, verify boundaries before comparing.

**H36-01** · Investigate

The cached environment omits the Rust toolchain pin and can refer to an unavailable profile.

- **Source** · `tools/bench/src/stress_ref/devenv.rs:12`
- **Verification** · Compare isolated revisions with only toolchain change and missing profile.

**H36-02** · Investigate

Concurrent revision runs and eviction can overwrite active worktrees and captures.

- **Source** · `tools/bench/src/stress_ref/cache.rs:108`
- **Verification** · Compare active standalone and batch ownership and retained captures with H29-01.

**H36-03** · Investigate

Empty metric maps can qualify as baselines even when effective workloads or hosts differ.

- **Source** · `tools/bench/src/stress_ref/baseline.rs:66`
- **Verification** · Reject empty sample pair and compare host and auto-fit identities.

### Benchmark statistics

**H37-01** · Investigate

CPU totals reuse rounded report values. Short or malformed rows can panic or lose observations.

- **Source** · `tools/bench/src/stress/phase.rs:31`, `tools/bench/src/stress_compare/table.rs:62`
- **Verification** · Compare low CPU samples with unrounded source, partial rows and nonfinite fields.

**H37-02** · Investigate

Repeated or overlapping capture directories can inflate the independent sample count.

- **Source** · `tools/bench/src/stress_compare.rs:47`
- **Verification** · Check equivalent paths and incomplete manifest vs separate runs.

**H38-01** · Investigate

Resolving moving references for each stage can compare different revisions within one batch.

- **Source** · `tools/bench/src/stress_batch.rs:157`
- **Verification** · Pin resolved revisions and verify all stages refer to same input.

**H38-02** · Investigate

A contender can mistake a newly created lock for stale state before the owner writes its identity.

- **Source** · `tools/bench/src/stress_batch/lane.rs:34`
- **Verification** · Group with H36-02, test concurrent acquisition and replacement in isolated directories.

**H38-03** · Investigate

Failed captures and incomplete paired blocks can count as complete comparisons.

- **Source** · `tools/bench/src/stress_batch/batch.rs:77`, `tools/bench/src/stress_batch/pair.rs:30`
- **Verification** · Check missing arms, complete order and failed metadata.

**H39-01** · Investigate

Single-factor estimates can use other treatments as controls, creating apparent gains against an unchanged baseline.

- **Source** · `tools/bench/src/stress_batch/cells.rs:30`, `tools/bench/src/stress_batch/analyze.rs:60`
- **Verification** · With a control of 10, treatment A at 10 and treatment B at 40, verify that A shows no improvement.

**H39-02** · Investigate

Measured zeros disappear alongside missing observations, biasing summaries of idle activity.

- **Source** · `tools/bench/src/stress_batch/gauges.rs:32`
- **Verification** · Keep logarithmic domain restrictions, check zero idle writes vs missing.

**H39-03** · Investigate

Repeated score reads and grid cloning can multiply analysis cost across metrics and treatments.

- **Source** · `tools/bench/src/stress_batch/cells.rs:30`, `tools/bench/src/stress_batch/batch.rs:174`
- **Verification** · Measure I/O, allocations and verdict parity with fixed captured inputs.

## Measurements and journeys

### Benchmark clients

**M01-01** · Investigate

Recycling DMA buffers on frame callbacks can write storage still held by the compositor.

- **Source** · `packages/stilra-wm/bench/src/dmabuf.rs:42`
- **Verification** · Simulate delayed release across more than two callbacks and compare independent release timelines.

**M01-02** · Investigate

Sending buffer pixels as logical damage can omit changed glyphs or toolbar pixels on scaled outputs.

- **Source** · `packages/stilra-wm/bench/src/buffers.rs:254`
- **Verification** · Test 2x toolbar and glyph updates versus full repaint.

**M01-03** · Investigate

Input coalescing under backpressure conflicts with the advertised commit per event.

- **Source** · `packages/stilra-wm/bench/src/surface.rs:38`
- **Verification** · Verify latency denominator and backpressure.

**M01-04** · Investigate

A stopped or unconfirmed capture can be counted and an output error may bypass child cleanup.

- **Source** · `packages/stilra-wm/bench/src/share_session.rs:16`, `packages/stilra-wm/bench/src/portal_cli.rs:60`
- **Verification** · Check stopped session, output failure and actual confirmed capture.

### Journey probes

**M02-01** · Investigate

Upload byte estimates are computed even when unused or replaced by actual totals.

- **Source** · `packages/stilra-wm/profile-probe/src/surfaces.rs:98`
- **Verification** · Measure disabled instrumentation and check routes before removing work.

**M02-02** · Investigate

Separate numeric motion labels currently agree but can drift as reasons change.

- **Source** · `packages/stilra-wm/profile-probe/src/motion.rs:5`, `packages/stilra-wm/profile/src/idle_motion.rs:23`
- **Verification** · Compare discriminants across production and report paths.

**M02-03** · Investigate

Synchronous frame requests, conversion and retained payloads may add avoidable latency or memory use.

- **Source** · `packages/stilra-wm/journey/src/host.rs:21`
- **Verification** · Profile CPU and allocations, preserve frame then codes and exact-length interpretation on one connection.

### Flow clients

**M03-01** · Investigate

Many modes compile into one example and some have no apparent in-tree caller. Establish external usage before pruning.

- **Source** · `packages/stilra-wm/flow-client/Cargo.toml`
- **Verification** · Check actual supported tooling and registrations before changing examples.

**M03-02** · Investigate

The client can patch a shared buffer after a frame callback but before release.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/window_client.rs:80`
- **Verification** · Pair with M01-01, verify delayed release on active capture journeys.

**M03-03** · Investigate

A flush is reported as a commit and all allocated resize buffers remain live.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/resize_client.rs:66`
- **Verification** · Verify confirmed delivery separately from flush and measure retained buffers.

**M04-01** · Needs verification

The color client requests information before the image description becomes ready.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/color_client/levels.rs:97`
- **Verification** · Confirm protocol sequencing for benchmark and color-preferred client with deferred event.

**M04-02** · Investigate

Unchecked values above 1023 can spill across XR30 channels and invalid mode suffixes need explicit handling.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/color_client/levels.rs:28`
- **Verification** · Test 1023, 1024 and unsupported modes while retaining alpha behavior.

**M04-03** · Investigate

Window and popup roles share pending configuration and scale-only events may fail to redraw.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/scale_events.rs:82`, `packages/stilra-wm/flow-client/examples/flow-client/scale_client.rs:146`
- **Verification** · Pair window and popup events, vary event order.

**M05-01** · Investigate

A boot fixture can close its input and lose the DMA client before observation.

- **Source** · `libs/support/journey-boot/src/dmabuf.rs:35`
- **Verification** · Check capture readiness and client liveness through observation.

**M05-02** · Investigate

The client interprets node selection differently from the compositor and may report unrelated capabilities.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/dmabuf_client/gpu.rs:72`, `packages/stilra-wm/flow-client/examples/flow-client/dmabuf_client/feedback.rs:37`
- **Verification** · Compare selected node, expected default and optional scanout.

**M05-03** · Investigate

Partial image timings include setup and callback waits, obscuring actual update cost.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/dmabuf_client/gpu.rs:153`
- **Verification** · Compare equal readiness barriers and valid changed rectangles.

**M06-01** · Investigate

Tracking only the last ordinary format can miss advertised HDR buffers and obscure stride mismatches.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/screencopy_client.rs:67`
- **Verification** · Verify HDR offer and stride independently from color sample checks.

**M06-02** · Investigate

Command dispatch disagrees with whitespace parsing and cached size variants can accumulate.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/screencopy_client.rs:81`
- **Verification** · Compare whitespace, malformed regions and long resize retention.

**M06-03** · Investigate

Checking size before stop can misreport shutdown. Replaced applications and changing constraints need fresh state.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/capture_client.rs:88`
- **Verification** · Verify stop before size, closed handle cleanup and new SHM requirements.

**M07-01** · Investigate

Late events can target mappings replaced by a newer pool generation.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/share_client/commands/frames.rs:63`
- **Verification** · Check delayed ready or damage after replacement against independently exercised consumers.

**M07-02** · Investigate

Waiting on an unknown or stopped stream can stall indefinitely.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/share_client/commands/frames.rs:137`
- **Verification** · Check terminal states and bounded progress.

**M08-01** · Investigate

Repeated blocking clipboard transfers can prevent dispatch of the writer needed to finish a read.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/client_clipboard.rs:23`, `packages/stilra-wm/flow-client/examples/flow-client/primary_client.rs:46`
- **Verification** · Verify dispatch progress with same-process writer and preserve primary vs regular semantics.

**M08-02** · Investigate

A shared MIME list lets one outstanding selection offer overwrite another.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/control_client.rs:117`
- **Verification** · Interleave two offers before selection and verify separate identities.

**M08-03** · Investigate

The input fixture requests hold gestures even on earlier protocol versions and assumes optional devices.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/input_client.rs:213`
- **Verification** · Negotiate earlier versions and missing capabilities explicitly.

**M09-01** · Investigate

Narrow resizes can yield invalid extents and every distinct size remains cached.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/open_client.rs:47`
- **Verification** · Check narrow extents and resource lifetime under repeated resizes.

**M09-02** · Investigate

Retaining only the last presented tag can lose out-of-order feedback and stall on discarded frames.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/presentation_client.rs:64`
- **Verification** · Simulate reordered completion, discarded frame and bounded progress.

**M09-03** · Investigate

Any failed round trip can satisfy a negative blur test, including an unrelated disconnect.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/blur_client.rs:193`
- **Verification** · Require intended error and distinguish unrelated disconnect.

**M10-01** · Investigate

One configured flag can unblock a second window on the wrong role event.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/protocols_client.rs:49`
- **Verification** · Test second window mapping amid unrelated configure.

**M10-02** · Investigate

A single synchronization point can miss late capture constraints and suppress copying.

- **Source** · `packages/stilra-wm/flow-client/examples/flow-client/policy_client/wlr.rs:24`
- **Verification** · Submit after actual readiness and distinguish unavailable vs delayed.

### Frame reports

**M11-01** · Investigate

Surface overlap with an output can be mistaken for visible client content even under complete occlusion.

- **Source** · `packages/stilra-wm/main/src/trace.rs:76`
- **Verification** · Test covered window and mirrored output against documented metric.

**M11-02** · Investigate

Surface and commit records can be evicted separately, leaving incomplete attribution.

- **Source** · `packages/stilra-wm/profile-report/src/frames/surfaces.rs:37`
- **Verification** · Compare truncated vs retained surface and commit histories.

**M11-03** · Investigate

The latest input device label can be attached to a maximum delay from another device.

- **Source** · `packages/stilra-wm/profile-report/src/frames/surfaces.rs:164`
- **Verification** · Use distinct keyboard and mouse delays on one present.

**M11-04** · Investigate

Stage coverage checks can find a removed emitter in comments or test text.

- **Source** · `packages/stilra-wm/profile-report/src/frames/stages.rs:104`
- **Verification** · Verify removed emitter cannot pass via fixture text.

**M12-01** · Investigate

An unrelated client commit can satisfy a pending launch request.

- **Source** · `packages/stilra-wm/profile-report/src/frames/gauges/spans.rs:50`
- **Verification** · Require matching client identity with intervening notification and concurrent requests.

**M12-02** · Investigate

Using submission time when presentation is unavailable can conflate submitted and displayed frames.

- **Source** · `packages/stilra-wm/profile-report/src/frames/gauges/trace.rs:49`
- **Verification** · Separate missing flip proof, delayed present and next generation.

**M12-03** · Investigate

Host feedback may never reach the timeline and aggregate lateness rules differ from timeline rules.

- **Source** · `packages/stilra-wm/profile-report/src/frames/timeline/presentation.rs:13`
- **Verification** · Check producer availability and timeline vs aggregate meaning before removal.

**M13-01** · Investigate

Exporting the sampler twice can shift the cutoff between JSON and VRAM observations.

- **Source** · `packages/stilra-wm/main/src/profile/dump.rs:134`, `packages/stilra-wm/main/src/profile/evidence.rs:293`
- **Verification** · Compare one immutable sampler snapshot across JSON and VRAM observations.

**M13-02** · Investigate

Reports receive empty phase metadata and global counters can span several captures.

- **Source** · `packages/stilra-wm/main/src/profile/evidence.rs:303`, `packages/stilra-wm/profile-report/src/gauges/scanout.rs:20`
- **Verification** · Check actual phase propagation, stale targets and boundaries across sequential captures.

**M14-01** · Investigate

Missing memory categories can appear as measured zero in compatibility fields.

- **Source** · `packages/stilra-wm/profile-report/src/memory/observe.rs:14`
- **Verification** · Compare observed smaps and rollup capabilities, preserve legacy fields and explicit missing state.

**M14-02** · Investigate

Tied virtual timestamps can make latest-snapshot selection disagree with mark order.

- **Source** · `packages/stilra-wm/profile-report/src/memory/snapshot.rs:14`
- **Verification** · Use repeated timestamps across consecutive marks and retain correct category grouping.

**M14-03** · Investigate

Completion signaling can lose a final asynchronous report failure.

- **Source** · `packages/stilra-wm/profile-report/src/offload.rs:37`
- **Verification** · Verify final reply on join failure and partial write errors with H16-02.

### Capture lifecycle

**M15-01** · Investigate

Rolling cleanup removes older captures before committing a successful replacement.

- **Source** · `packages/stilra-wm/profile/src/rolling.rs:87`
- **Verification** · Verify failed publication preserves prior captures and unrelated files in isolated fixtures.

**M15-02** · Investigate

Cancellation and timeout can be treated as missing prompt tools, triggering another prompt.

- **Source** · `packages/stilra-wm/profile/src/workload.rs:57`
- **Verification** · Ensure blank cancellation and timeout do not prompt twice.

**M15-03** · Investigate

Loss detection checks overwritten events but misses drops. Several capture modes maintain separate sampler logic.

- **Source** · `packages/stilra-wm/profile/src/cli/loss.rs:7`, `packages/stilra-wm/profile/src/rolling.rs:28`
- **Verification** · Separate dropped vs overwritten events, retained segments and clock semantics.

**M16-01** · Code evidence

A timed recording can finish without stopping the compositor it launched.

- **Source** · `packages/stilra-wm/profile/src/record/mod.rs:196`
- **Verification** · Check recording ownership, post-save state, errors and pre-existing sessions against configuration.md:74.

**M16-02** · Investigate

Slow resource sampling can indefinitely defer polling for stop requests and GPU readings.

- **Source** · `packages/stilra-wm/profile/src/record/mod.rs:110`
- **Verification** · Delayed samples must process queued stop and keep shutdown bounded.

**M16-03** · Investigate

Reading commands in one chunk and matching prefixes can misinterpret fragments or accept unrelated commands.

- **Source** · `packages/stilra-wm/profile/src/record/mod.rs:79`
- **Verification** · Test command boundaries and changed PID between request and dump.

**M16-04** · Investigate

Component discovery repeats and a restarted responder can supply a dump attributed to a previous process.

- **Source** · `packages/stilra-wm/profile/src/record/mod.rs:231`
- **Verification** · Restart the responder during a dump, inject a worker failure and measure repeated component discovery.

**M17-01** · Investigate

Missing indexed segments may escape accounting and rereading selected data can obscure failures.

- **Source** · `packages/stilra-wm/profile/src/session_segments/mod.rs:72`
- **Verification** · Test missing indexed segment and failed second read with skipped and analyzed counts.

**M17-02** · Investigate

Deduplication omits event payload and multiplicity, potentially dropping distinct simultaneous events.

- **Source** · `packages/stilra-wm/profile/src/session_segments/scan.rs:22`
- **Verification** · Keep simultaneous counters for different surfaces and repeated identical events.

### Resource accounting

**M18-01** · Investigate

Cached session membership can preserve transient failures and current configuration may differ from the recorded state.

- **Source** · `packages/stilra-wm/profile/src/proc/mod.rs:66`, `packages/stilra-wm/profile/src/metadata.rs:39`
- **Verification** · Verify updated configuration origin and task identity on repeated samples.

**M18-02** · Investigate

Repeated full tree scans can inflate sampling costs while partial descriptor counts look complete.

- **Source** · `packages/stilra-wm/profile/src/proc/mod.rs:88`, `packages/stilra-wm/profile/src/proc/read.rs:183`
- **Verification** · Measure cache walks and distinguish known zero from missing fields.

**M19-01** · Investigate

Memory availability drives coverage labels even for valid engine-only or partially reset samples.

- **Source** · `packages/stilra-wm/profile/src/proc/gpu/mod.rs:116`
- **Verification** · Check engine-only client and partial counter reset.

**M19-02** · Investigate

A fixed initial device list omits later devices and mixed presentation evidence can skew reported intervals.

- **Source** · `packages/stilra-wm/profile/src/gpu_state.rs:13`, `packages/stilra-wm/profile/src/resources/summary.rs:13`
- **Verification** · Verify late device and distinguish presented from unpresented activity.

**M20-01** · Needs verification

Keys omit identifying client or route labels and can collapse distinct observations.

- **Source** · `packages/stilra-wm/profile/src/scores.rs:12`
- **Verification** · Check reordered client peaks and distinct routes from real writer through score export.

**M20-02** · Needs verification

Frame cadence counts both endpoints as intervals and scanout fields need alignment with the producer.

- **Source** · `packages/stilra-wm/profile/src/gauges/client.rs:23`
- **Verification** · Check two intervals over three timestamps, multiple outputs and real direct frame flags.

**M20-03** · Investigate

Thread IDs can be reused and missing or reset counters can distort deltas.

- **Source** · `packages/stilra-wm/profile/src/gauges/process.rs:20`
- **Verification** · Use task lifetime and test interior reset, sparse series and explicit zeros.

**M21-01** · Investigate

Many frames can inherit the same earlier clock sample despite irregular sampling intervals.

- **Source** · `packages/stilra-wm/profile/src/gpu_clients/mod.rs:86`
- **Verification** · Verify device identity, stale samples, actual sample intervals and clock attribution.

**M21-02** · Investigate

Sorting all events before filtering adds work. Manual GPU pass IDs can drift from producer order.

- **Source** · `packages/stilra-wm/profile/src/gpu_clients/clients.rs:40`, `packages/stilra-wm/profile/src/gpu_jobs/mod.rs:14`
- **Verification** · Check M22-02 input reduction before profiling, cross-test emitted pass names.

### Trace attribution

**M22-01** · Investigate

Global timestamp joins can assign commits to unrelated outputs or overwrite coincident dispatches.

- **Source** · `packages/stilra-wm/profile/src/flows.rs:45`, `packages/stilra-wm/profile/src/attribution/links.rs:48`
- **Verification** · Compare simultaneous outputs, repeated dispatch and float timestamp roundtrip.

**M22-02** · Investigate

Read errors and missing event arrays can silently become an incomplete merged trace.

- **Source** · `packages/stilra-wm/profile/src/trace.rs:134`
- **Verification** · Compare failed enumeration vs valid empty stream.

**M23-01** · Investigate

Button state inferred inside each short bucket loses drags spanning bucket boundaries.

- **Source** · `packages/stilra-wm/profile/src/episodes/classify.rs:36`
- **Verification** · Simulate drag lasting across 500ms boundary without repeated press.

**M23-02** · Investigate

Selecting spans by end time excludes work that overlaps the entire observation window.

- **Source** · `packages/stilra-wm/profile/src/repaint/mod.rs:39`
- **Verification** · Check intended attribution and overlapping parent and worker samples.

**M24-01** · Code evidence

The profiler treats packed HDR flags including opacity as part of the transfer function ID.

- **Source** · `packages/stilra-wm/profile/src/work.rs:86`, `packages/stilra-wm/main/src/render/gpu/hdr.rs:290`
- **Verification** · Test plain and packed source codes including overlays, direct and ICC and attempted vs completed pass.

**M24-02** · Investigate

Separate shared memory decoders disagree on encoded change counts and geometry.

- **Source** · `packages/stilra-wm/profile/src/work/pixels.rs:23`, `packages/stilra-wm/profile/src/work/shm.rs:54`
- **Verification** · Compare valid and malformed producer records across totals and geometry.

**M25-01** · Investigate

CPU deltas respect process lifetimes but aggregation by PID alone can combine different programs.

- **Source** · `packages/stilra-wm/profile/src/glance/mod.rs:75`
- **Verification** · Use two distinct starts and names on same PID.

**M25-02** · Investigate

Charging spans by start time alone can move work across diagnosis boundaries.

- **Source** · `packages/stilra-wm/profile/src/diag_stats/mod.rs:170`
- **Verification** · Test nested overlap and clipped boundaries against phase report.

**M26-01** · Investigate

Callback spans from all outputs are compared with the maximum refresh rate of a single output.

- **Source** · `packages/stilra-wm/profile/src/rules/rate.rs:106`
- **Verification** · Compare two identical refresh outputs, distinguish spans from callbacks.

**M26-02** · Investigate

Growth estimates can cross process lifetimes when identifiers are reused.

- **Source** · `packages/stilra-wm/profile/src/rules_global/process.rs:20`
- **Verification** · Check PID reuse and profiler subtraction across distinct process generations.

### Profiler verification

**M27-01** · Investigate

Four emitted events are marked future and quoted references can masquerade as production emitters.

- **Source** · `packages/stilra-wm/profile/src/spanmap/data/mod.rs:40`, `packages/stilra-wm/profile/src/evaluate/span_map.rs:37`
- **Verification** · Trace production emission and source detection excluding bare comments.

**M27-02** · Investigate

One test launches all fifteen scenarios concurrently regardless of the surrounding test scheduler.

- **Source** · `packages/stilra-wm/profile/src/evaluate/run_case.rs:135`
- **Verification** · Measure baseline and job contention, retain all 15 independent scenarios.

**M28-01** · Investigate

The first latency bucket shows an impossible negative range and the saturated bucket shows a finite upper limit.

- **Source** · `packages/stilra-wm/profile/src/extras/markdown.rs:7`
- **Verification** · Verify producer bucket boundaries for zero, first and last observed bins.

**M28-02** · Investigate

Individually published files can leave a mixture of old and new results after a failed rerun.

- **Source** · `packages/stilra-wm/profile/src/report/mod.rs:50`
- **Verification** · Check failing rerun coherence and preserve prior proven bundle.

**M29-01** · Investigate

Pointer input can receive a keyboard label in stack evidence.

- **Source** · `packages/stilra-wm/profile/src/stacks/windows.rs:139`
- **Verification** · Check mixed input events and merged evidence scope.

**M29-02** · Investigate

Service reporting rereads and fully parses traces after the streaming merge.

- **Source** · `packages/stilra-wm/profile/src/services/mod.rs:159`
- **Verification** · Profile large capture and preserve per-source reports.

**M30-01** · Investigate

Pipe and worker failures can disappear and reader lifetime can exceed the direct process deadline.

- **Source** · `packages/stilra-wm/profile/src/perf/run.rs:34`
- **Verification** · Inject pipe failures and verify bounded teardown after the child exits.

**M30-02** · Investigate

Failed symbol commands or link creation may leave partial evidence without a visible fallback reason.

- **Source** · `packages/stilra-wm/profile/src/perf/decode/build_ids.rs:30`
- **Verification** · Check partial output provenance and fallback visibility.

### Stack and memory reports

**M31-01** · Investigate

Early exit by start time on an end-sorted list can skip overlapping off-CPU work.

- **Source** · `packages/stilra-wm/profile/src/stack_windows/mod.rs:98`
- **Verification** · Test overlapping off-CPU row straddling entire window.

**M31-02** · Investigate

Reprocessing an existing report can read products from later analysis stages and change the result.

- **Source** · `packages/stilra-wm/profile/src/stacks/mod.rs:310`
- **Verification** · Check idempotence after stale frames evidence.

**M31-03** · Investigate

Permissive numeric conversion can erase type errors and lose precision for large timestamps.

- **Source** · `packages/stilra-wm/profile/src/stacks/heap.rs:9`, `packages/stilra-wm/profile/src/stack_windows/exclusive.rs:8`
- **Verification** · Verify integer timestamps beyond exact double precision and typed completeness.

**M32-01** · Investigate

Activity bins can drop route-only events and normalize a partial second as a complete interval.

- **Source** · `packages/stilra-wm/profile/src/idle_motion.rs:165`
- **Verification** · Compare incomplete final interval and capture-wide reason totals.

**M32-02** · Investigate

Absent CPU samples can become zero overhead and PID-only matching can combine process generations.

- **Source** · `packages/stilra-wm/profile/src/idle_budget/mod.rs:134`
- **Verification** · Require separate unknown, measured zero and reused PID cases.

**M33-01** · Investigate

Missing process mappings can appear as zero aggregate usage, suggesting a false release.

- **Source** · `packages/stilra-wm/profile/src/memory/mod.rs:141`
- **Verification** · Exercise one missing process and partial source coverage without implying release.

**M33-02** · Investigate

Serialized mapping owners omit process start identity despite internal lifetime tracking.

- **Source** · `packages/stilra-wm/profile/src/memory/mod.rs:65`
- **Verification** · Carry lifetime through report and verify same PID reuse against M18-01 and M25-01.

**M34-01** · Investigate

Phase coverage can be labeled observed despite inconsistent checkpoint identities.

- **Source** · `packages/stilra-wm/profile/src/memory_diagnostics/phases.rs:29`
- **Verification** · Keep observations, verify completeness and consistency with hotspot rules.

**M34-02** · Investigate

Each missing gauge triggers another scan of both endpoint key sets.

- **Source** · `packages/stilra-wm/profile/src/memory_diagnostics/owners.rs:29`
- **Verification** · Profile disjoint full endpoint key sets and verify complete/partial basis identity.

**M35-01** · Investigate

Symbol lookup may use the current executable despite an explicit mismatch with the recorded build.

- **Source** · `packages/stilra-wm/profile/src/memory_tree/symbols.rs:97`
- **Verification** · Retain unresolved offsets on known mismatch and separate legacy evidence.

**M35-02** · Investigate

Fixed 4096-byte rounding can misstate allocation sizes on systems with other page sizes.

- **Source** · `packages/stilra-wm/profile/src/memory_tree/pixels.rs:10`
- **Verification** · Compare captured pages vs host, measured PSS and estimated mapping totals.

**M35-03** · Investigate

Independent readers need separate fixtures. DMA pacing and host metadata setup may safely share implementation.

- **Source** · `packages/stilra-wm/profile/src/stacks/windows/sidecars_tests.rs:31`, `packages/stilra-wm/flow-client/examples/flow-client/dmabuf_client/gpu.rs:200`, `packages/stilra-wm/profile/src/record/mod.rs:239`
- **Verification** · Preserve independent reader assertions, callback timing and capture identity across modes.

### Journey infrastructure

**M36-01** · Investigate

The custom runner accepts some unsupported options and has limited execution coverage beyond argument parsing.

- **Source** · `libs/support/unit/src/args.rs:42`
- **Verification** · Compare advertised arguments and exact selection for pass, ignored, expected panic and Result failures.

**M37-01** · Investigate

Empty readiness can pass, repeated wakeups can defeat waits and a skip record can fail silently.

- **Source** · `libs/support/test/src/process.rs:41`, `libs/support/test/src/needs.rs:43`
- **Verification** · Test empty readiness, absolute deadline and failed evidence persistence.

**M37-02** · Investigate

The fixture writer allows an empty kind that its own parser rejects.

- **Source** · `libs/support/fixtures/src/lib.rs:90`
- **Verification** · Keep allowed empty fields independent of invalid kind.

**M38-01** · Investigate

Repeated wakeups can stop the timeout advancing and simultaneous launches can truncate each other's logs.

- **Source** · `libs/support/journey/src/journey.rs:216`, `libs/support/journey/src/app.rs:35`
- **Verification** · Verify interrupted sleeper timeout and separate logs for simultaneous instances.

**M38-02** · Investigate

Catalog checks do not compare the declared name with the compiled test path.

- **Source** · `libs/support/journey/src/catalog.rs:85`
- **Verification** · Join the catalog with a compiled listing by package, binary and full test name. Include the P69 zero-selection case.

**M39-01** · Investigate

Clipping at SDR white makes different HDR highlight levels look identical.

- **Source** · `libs/support/journey/src/hdr.rs:150`
- **Verification** · Distinguish PQ neutrals at 400 and 1000 nits.

**M39-02** · Investigate

A fixed sample location and deadline can misjudge small outputs or slower environments.

- **Source** · `libs/support/journey/src/hdr.rs:312`
- **Verification** · Check small outputs and scaled waits.

**M39-03** · Investigate

Comparing flattened pixels without dimensions can misalign coordinates or omit changes.

- **Source** · `libs/support/journey/src/frame.rs:215`
- **Verification** · Check unequal dimensions and trailing changes.

**M40-01** · Investigate

Different clipped regions can compare equal and repeated log scans may add avoidable work.

- **Source** · `libs/support/journey/src/files_a.rs:282`
- **Verification** · Test empty regions, shifted frames and growing logs.

**M40-02** · Investigate

Continuous wakeups can prevent timeout progress while delayed replies need continued dispatch.

- **Source** · `libs/support/journey/src/portalshare/wait.rs:83`
- **Verification** · Bound busy and idle waits and verify reply deadlines.

**M40-03** · Investigate

A failed fixture read can resemble completion and a disconnected receiver can lose evidence.

- **Source** · `libs/support/journey/src/lockgreet.rs:171`
- **Verification** · Inject read failure and receiver loss.

### Boot journeys

**M41-01** · Investigate

Zero repetitions can produce success without exercising a case. Validate unknown options explicitly.

- **Source** · `libs/support/journey-boot/src/main.rs:60`
- **Verification** · Reject silent no-op, preserve per-case reporting.

**M41-02** · Investigate

Host memory estimates can exceed container limits and full snapshots can dominate small runs.

- **Source** · `libs/support/journey-boot/src/gate.rs:37`, `libs/support/journey-boot/src/host.rs:103`
- **Verification** · Measure under memory limits and selected cases.

**M41-03** · Investigate

Lifecycle evidence may treat unavailable process observations as proof that no clients remain.

- **Source** · `libs/support/journey-boot/src/sandbox.rs:34`
- **Verification** · Distinguish unavailable process observations from empty lists.

**M42-01** · Investigate

Repeated case labels can receive delayed messages after a direct child has exited.

- **Source** · `libs/support/journey-boot/src/agent.rs:106`
- **Verification** · Exercise successive runs with trailing messages.

**M42-02** · Investigate

Nested window queries and FIFO operations can exceed the outer deadline.

- **Source** · `libs/support/journey-boot/src/control.rs:178`
- **Verification** · Verify bounded completion with stalled peers.

**M43-01** · Investigate

A path existence check can count an unavailable DMA fixture as a successful run.

- **Source** · `libs/support/journey-boot/src/dmabuf.rs:35`
- **Verification** · Distinguish skipped, required and executed runs.

**M43-02** · Investigate

Direct frame sampling assumes valid extents and can read padding instead of pixels.

- **Source** · `libs/support/journey-boot/src/browser.rs:29`, `libs/support/journey-boot/src/proflogs.rs:214`
- **Verification** · Compare small and padded images.

**M44-01** · Investigate

Missing timers or dispatch counts can satisfy idle and load assertions.

- **Source** · `libs/support/journey-boot/src/profperf.rs:256`
- **Verification** · Remove fields individually and check zero dispatch.

**M44-02** · Investigate

Malformed records or incomplete archives can weaken proof that the expected GPU activity occurred.

- **Source** · `libs/support/journey-boot/src/profgpu_checks.rs:194`, `libs/support/journey-boot/src/profkey.rs:237`
- **Verification** · Test incomplete traces and failed extraction.

## Second snapshot

This update extends the first snapshot with L164–L184, P158–P168 and M45–M53. The [screenshot reports](#screenshot-reports) appear at the top.

### Libraries and shared services update

#### Files rename · update

**L164** · Confirmed

End on a tightly wrapped filename moves the caret to the next line because one byte offset represents both visual positions.

- **Source** · `libs/toolkit/ui-core/src/text_edit/wrapped.rs:46–49`, `libs/toolkit/ui-core/src/text_edit/wrapped.rs:216–230`, `packages/stilra-files/main/src/app/ops_ui/names.rs:95–109`
- **Verification** · Test repeated End, Shift+End and vertical movement on hard wraps and breaks after spaces.

#### Text fields · update

**L165** · Investigate

Read-only painting ignores reserved width and can draw borders even for unframed fields. The intended public contract is unclear.

- **Source** · `libs/toolkit/ui-core/src/widgets/text_field.rs:103–108`, `libs/toolkit/ui-core/src/widgets/text_field.rs:139–176`
- **Verification** · Confirm external consumers and compare editable and read-only views with a reserved action area.

#### UI shadows · update

**L166** · Investigate

A shadow cutout uses independently rounded dimensions, potentially darkening a one-pixel strip of translucent fill at fractional scales.

- **Source** · `libs/toolkit/ui-core/src/shadow.rs:80–104`, `libs/platform/scale/src/lib.rs:98–121`
- **Verification** · Compare interior alpha at each position phase at 125 percent scale using fresh and reused shapes.

#### Panel glass · update

**L167** · Investigate

The panel shadow described as a margin also shades the entire area behind translucent glass. Intended contrast is unclear.

- **Source** · `libs/toolkit/ui-core/src/widgets/brush.rs:211–218`, `libs/toolkit/ui-core/src/widgets/brush.rs:289–300`
- **Verification** · Compare center pixels with matched tint, backdrop and frost settings, then confirm the intended appearance.

#### Font tests · update

**L168** · Confirmed

A test for shared glyph cache keys only checks successful retrieval, which also succeeds on cache misses.

- **Source** · `libs/toolkit/font/src/lib.rs:307–330`
- **Verification** · Check unchanged cache bytes for two parses sharing an allocation and an increase for separate owned storage.

**L175** · Confirmed

The variable-font width test measures shaping advances and cannot detect incorrect custom outline interpolation or component placement.

- **Source** · `libs/toolkit/font/tests/shaping.rs:97–105`, `libs/toolkit/font/src/layout.rs:117–165`, `libs/toolkit/font/src/outline.rs:99–107`
- **Verification** · Compare reference points or rendered coverage at multiple weights for simple and accented composite glyphs with fresh and reused caches.

#### Text layout · update

**L169** · Investigate

Wrapping shapes the entire remaining paragraph for each line, potentially repeating substantial work for narrow labels.

- **Source** · `libs/toolkit/font/src/layout.rs:265–306`, `libs/toolkit/ui-core/src/text/mod.rs:315–325`
- **Verification** · Measure total shaped characters and allocations for one, three and many lines while checking breaks and kerning.

**L170** · Ellipsis fixed · bidirectional layout unsupported

`5e46f7786` [tests mixed filenames](../libs/toolkit/font/tests/shaping.rs) with a pinned subset font. A separate DejaVu Sans probe retained fitting prefixes on 11 labels and selected the expected digits in eight filenames. [Layout](../libs/toolkit/font/src/layout.rs) remains left-to-right. Hebrew stayed in input order, Arabic joining changed prefix widths and combining marks shared caret positions. Visual ordering and selection for right-to-left scripts remain unsupported.

Shaping forces left-to-right direction and can fall back to individual glyphs for complex substitutions. Supported scripts need clarification.

- **Source** · `libs/toolkit/font/src/layout.rs:126–132`, `libs/toolkit/font/src/layout.rs:147–206`, `libs/toolkit/font/src/plan.rs:28`
- **Verification** · Confirm script support and check visual order, selection and ellipsis on Arabic, Hebrew and mixed-digit filenames.

#### Glyph cache · update

**L171** · Investigate

One glyph above the one-megabyte budget can evict all other entries and remain cached itself.

- **Source** · `libs/toolkit/font/src/glyph_cache.rs:99–116`, `libs/toolkit/font/src/bitmap.rs:120–138`
- **Verification** · Confirm whether the budget is a target or limit and check admission and recovery for a large valid mask.

#### Font loading · update

**L172** · Investigate

An index can return a live face for an overwritten path without checking the file, unlike loading through the direct shared reader.

- **Source** · `libs/toolkit/font/src/discovery.rs:154–173`, `libs/toolkit/font/src/discovery/live.rs:20–65`
- **Verification** · Define index snapshot behavior and compare same-index and fresh loads while holding the previous font.

#### Font index · update

**L173** · Confirmed

The filtered snapshot reader rejects a truncated record but the fallback reader can silently skip it and accept a partial index.

- **Source** · `libs/toolkit/font/src/discovery/cache.rs:91–132`, `libs/toolkit/font/src/discovery.rs:107–117`
- **Verification** · Truncate only the last font record after intact directory records and compare both warm readers with a fresh scan.

**L174** · Investigate

A scan can omit a font still being copied and cache a directory snapshot that remains current after the write finishes.

- **Source** · `libs/toolkit/font/src/discovery.rs:245–284`, `libs/toolkit/font/src/discovery/cache.rs:183–196`
- **Verification** · Finish copying a font in place after a settled directory snapshot and verify subsequent discovery sees it.

#### Window icons · update

**L176** · Investigate

Scaled painting can pass the original dimensions to the rasterizer after the pixel icon clamps its side to 512. The known drag caller stays within this limit.

- **Source** · `libs/toolkit/icons/src/lib.rs:162–180`, `libs/toolkit/icons/src/pixel_icon.rs:109–110`, `libs/toolkit/raster/src/effects/sampling.rs:145`
- **Verification** · Check public requests at and above 512 against window and theme icons and use consistent effective dimensions.

#### Icon scaling · update

**L177** · Confirmed

Repeated halving drops the last row and column of odd-sized icons and can erase border details.

- **Source** · `libs/toolkit/icons/src/load.rs:72–82`, `libs/toolkit/icons/src/load.rs:102–118`
- **Verification** · Reduce a 5×5 icon with a contrasting bottom and right border to 2×2, checking coverage and premultiplied alpha.

#### Launcher artwork · update

**L178** · Investigate

Embedded AppImage artwork and misses are cached by path alone and may stay stale after updating an executable in place.

- **Source** · `libs/toolkit/icons/src/window.rs:87–96`, `libs/toolkit/icons/src/window.rs:146–165`, `packages/stilra-panel/main/src/render/sync.rs:84–86`
- **Verification** · Replace an image at the same path, relaunch after a previous miss and check late responses.

#### Files icons · update

**L179** · Confirmed

The shared generic icon loader and Files type artwork loader define the same small and tile sizes separately.

- **Source** · `libs/toolkit/icons/src/file_symbols.rs:5–6`, `packages/stilra-files/ops/src/loader/icons.rs:8–10`
- **Verification** · Check both size sets against current list and grid zoom levels and guard them against unintended drift.

#### Files artwork · update

**L180** · Confirmed

Files stops at the first matching theme file even if decoding fails, while regular icon loading retries alternate formats and directories.

- **Source** · `packages/stilra-files/ops/src/launcher.rs:80–91`, `libs/toolkit/icons/src/resolver.rs:39–51`, `libs/toolkit/icons/src/resolver.rs:188–204`
- **Verification** · Use a broken PNG beside a valid SVG and compare fallback across callers while preserving preview limits.

#### Icon lookup · update

**L181** · Investigate

Parallel theme loading queues repeated requests independently and may decode a failed candidate again during fallback.

- **Source** · `libs/toolkit/icons/src/themes.rs:162–214`, `libs/toolkit/icons/src/file_symbols.rs:19–25`
- **Verification** · Count duplicate and fallback decode attempts and compare serial and parallel pixels with both feature settings.

#### Icon themes · update

**L182** · Investigate

The first readable theme index masks other copies even if it cannot be parsed. Unreadable or oversized local copies instead permit fallback.

- **Source** · `libs/toolkit/icons/src/theme.rs:120–129`, `libs/toolkit/icons/src/theme/tests.rs:18–32`
- **Verification** · Confirm override policy with a malformed local header, a deliberately empty valid theme and a usable system copy.

#### Theme cache · update

**L183** · Investigate

An icon added below an existing theme directory may remain invisible after cache expiry because freshness checks only compare the top-level directory.

- **Source** · `libs/toolkit/icons/src/theme_cache.rs:65–72`, `libs/toolkit/icons/src/lookup.rs:200–218`
- **Verification** · Add a nested SVG without rewriting the index and compare lookup after expiry with a fresh uncached search.

#### Icon benchmarks · update

**L184** · Confirmed

The theme-chain benchmark only constructs a lazy resolver, and the raster benchmark can count zero successes on a PNG-based theme.

- **Source** · `libs/toolkit/icons/benches/icons.rs:27–61`, `libs/toolkit/icons/src/themes.rs:43–57`
- **Verification** · Separate construction from first theme access, identify the installed subset and count actual rasterizations by format.

### Applications and compositor update

#### Display color · update

**P158** · Investigate

Switching one headless display from HDR to SDR while another stays in HDR can leave SDR brightness and night light unapplied.

- **Source** · `packages/stilra-wm/main/src/output/output_scale.rs:159–190`, `packages/stilra-wm/main/src/render/sdr_output.rs:92–114`
- **Verification** · Compare mixed startup with manual and automatic transitions at 60% brightness, checking both outputs.

**P161** · Investigate

A successful HDR command for one display can reapply the home display’s runtime white to every monitor, even when signalling stays unchanged.

- **Source** · `packages/stilra-wm/main/src/ctl/live_hdr.rs:13–30`, `packages/stilra-wm/main/src/render/color_control.rs:168–177`
- **Verification** · Use displays with different saved white levels. Repeat a targeted mode command and verify each display’s white and metadata independently.

#### Monitor settings · update

**P159** · Investigate

Display planning can ignore HDR and variable refresh settings keyed by monitor description even though the guide gives them precedence over connector settings.

- **Source** · `packages/stilra-wm/kms/src/plan/hdr_request.rs:8–24`, `packages/stilra-wm/kms/src/plan/vrr.rs:32–40`, `docs/usage/monitors.md:5–19`
- **Verification** · Set conflicting connector and description values, move the monitor and check planned and reported modes with and without command-line overrides.

**P160** · Investigate

HDR configuration reload can clear active runtime choices while status still reports them. Adding a display block without HDR settings can also reset choices.

- **Source** · `packages/stilra-wm/kms/src/plan/hdr_request.rs:55–75`, `packages/stilra-wm/main/src/ctl/live.rs:93–109`
- **Verification** · Compare settings, displayed state and status after unrelated edits, HDR edits, one refused display and persistent commands.

**P162** · Confirmed

The display guide promises per-output brightness, night light and ICC profiles, but the named output parser accepts only layout, HDR and variable refresh settings.

- **Source** · `docs/usage/display.md:36`, `packages/stilra-wm/core/src/config/parser/output_named.rs:8–18`
- **Verification** · Parse named and shared color options. Distinguish shared tuning from separately stored monitor white in the guide.

**P163** · Investigate

A monitor description explicitly setting primary to no cannot override a connector setting of yes because the merge loses the distinction between absent and disabled.

- **Source** · `packages/stilra-wm/core/src/config/named_output.rs:110–148`, `packages/stilra-wm/core/src/config/parser/output_named.rs:122–132`
- **Verification** · Combine an internal screen and external monitor. Compare both block orders, omitted primary and explicit no.

#### Monitor layout · update

**P164** · Investigate

A known monitor returning on a different connector may initially use the old connector’s scale and position because layout runs before identity refresh.

- **Source** · `packages/stilra-wm/main/src/output/settings.rs:151–167`, `packages/stilra-wm/main/src/output/hotplug.rs:22–35`, `packages/stilra-wm/kms/src/heads/known.rs:34–77`
- **Verification** · Reconnect one monitor ID at the same mode on two differently configured ports. Compare the first announcement and a second refresh.

**P165** · Investigate

The remembered monitor list evicts the earliest registered absent monitor even when a different monitor has been away longer.

- **Source** · `packages/stilra-wm/kms/src/heads/known.rs:93–112`, `packages/stilra-wm/kms/src/heads/known/tests.rs:81–90`
- **Verification** · Remember 32 displays, revisit the oldest and add a new one. Check which display gives up its workspace identity.

**P166** · Investigate

ScalePolicy records the first display’s configured scale as primary even when another is chosen. No direct Rust reader was found.

- **Source** · `packages/stilra-wm/output/src/apply.rs:116–120`, `packages/stilra-wm/output/src/outputs.rs:157–167`
- **Verification** · Check public API consumers and equality comparisons before removing or correcting the cached value.

#### Pointer layout · update

**P167** · Investigate

Clamping each motion to the last pixel center can prevent small positive pointer movements from accumulating across a display boundary.

- **Source** · `packages/stilra-wm/input/src/space.rs:53–65`, `packages/stilra-wm/output/src/outputs.rs:144–152`
- **Verification** · At x=799 on an 800-pixel display compare four quarter-pixel steps with one full step. Repeat in reverse and at fractional scales.

**P168** · Investigate

Pointer movement outside the display rectangles allocates and scans monitor connectivity on every event, including long motions along a blocked edge.

- **Source** · `packages/stilra-wm/input/src/space.rs:73–176`
- **Verification** · Measure allocations and latency along gaps with two and ten displays. Preserve diagonal access and gap sliding.

### Measurements and journeys update

#### Service fixtures · update

**M45-01** · Investigate

Waiting for a matching message restarts the full timeout on every unrelated arrival, allowing a busy peer to postpone failure indefinitely.

- **Source** · `libs/support/fakes/src/bus.rs:74`, `libs/support/fakes/src/runner.rs:59`
- **Verification** · Flood the fixture with unrelated messages, require a bounded timeout and preserve queued messages for their own consumers.

**M45-02** · Investigate

An overdue scripted transition supplies a zero timer interval, which disarms the timer and can stall later transitions until unrelated bus activity.

- **Source** · `libs/support/fakes/src/zerotier.rs:137`, `libs/support/fakes/src/bus.rs:121`, `libs/platform/sys/src/event/timer.rs:124`
- **Verification** · Advance past the first scheduled tick without bus traffic. Check progress and explicit handling of a zero period.

**M45-03** · Investigate

Service errors and failed joins are discarded. A failed UDisks reply can surface only as a delayed client timeout.

- **Source** · `libs/support/fakes/src/runner.rs:122`, `libs/support/fakes/src/runner.rs:187`, `libs/support/fakes/src/udisks.rs:123`
- **Verification** · Close the test bus during a pending call and verify the original failure reaches the test promptly.

#### Scripted peers · update

**M46-01** · Investigate

An earlier short-lived owner can leave an acquisition event queued, causing a wait to succeed after the name has already been released.

- **Source** · `libs/support/fakes/src/prompter.rs:75`, `libs/support/fakes/src/bus.rs:74`, `libs/support/fakes/src/stress.rs:72`
- **Verification** · Queue acquisition and release before a negative ownership reply. Require the current owner and compare the benchmark portal wait.

**M46-02** · Code evidence

Missing test bus support can make scripted peer and file chooser tests return success without exercising assertions.

- **Source** · `libs/support/fakes/tests/scripted.rs:207`, `libs/support/fakes/tests/filechooser.rs:33`
- **Verification** · Distinguish missing capability, broken setup and successful execution in test reports.

**M46-03** · Investigate

Malformed command and environment elements can disappear during request decoding, leaving assertions with a plausible shortened list.

- **Source** · `libs/support/fakes/src/greetd.rs:81`, `libs/support/fakes/src/greetd.rs:110`
- **Verification** · Compare a valid request with a mixed-type argument list, missing fields and invalid text.

#### Audio fixtures · update

**M47-01** · Investigate

A single subscription mask represents all clients and events are broadcast across sockets. This can hide missing subscriptions or give a second client unrelated updates.

- **Source** · `libs/support/fakes/src/pulse.rs:70`, `libs/support/fakes/src/pulse_answer.rs:105`, `packages/stilra-panel/main/tests/journeys/journey_sound_apps.rs:95`
- **Verification** · Subscribe two clients to different event sets, change one subscription and verify independent delivery.

**M47-02** · Investigate

Disconnected clients remain in the shared writer list until teardown and a blocked write can stall unrelated subscribers.

- **Source** · `libs/support/fakes/src/pulse.rs:73`, `libs/support/fakes/src/pulse.rs:161`
- **Verification** · Repeat reconnects while tracking descriptors, then stall one reader and check continued delivery and bounded shutdown.

#### Window fixtures · update

**M48-01** · Investigate

The Wayland test waits for stdout after one dispatch even if the client's synchronization request arrives later. EOF can loop without progress.

- **Source** · `libs/support/fakes/tests/wl_window.rs:273`, `libs/support/fakes/src/wl_window.rs:131`
- **Verification** · Delay synchronization after commit, disconnect before the mapped message and check bounded failure.

**M48-02** · Investigate

The paste deadline ends before incremental transfer starts. An absent FIFO writer or missing final property update can leave the fixture blocked.

- **Source** · `libs/support/fakes/src/x11_clipboard.rs:243`, `libs/support/fakes/src/x11_clipboard.rs:270`, `libs/support/fakes/src/x11_clients.rs:25`
- **Verification** · Stop the peer before the next chunk or FIFO byte and verify timeout, cleanup and normal long paste.

**M48-03** · Investigate

Temporary directories survive fixture cleanup and feeding too few bytes can leave a joined client blocked on the still-open FIFO.

- **Source** · `libs/support/fakes/tests/support/mod.rs:24`, `libs/support/fakes/tests/support/mod.rs:167`
- **Verification** · Use an isolated temporary root and verify cleanup after success, missing input and a failing client.

#### JSON evidence · update

**M49-01** · Code evidence

The duplicate split-member guard only activates after an array. A scalar followed by an array can leave the same trace key in both metadata and event ranges.

- **Source** · `libs/support/json/src/split.rs:53`, `libs/support/json/src/tests.rs:89`, `packages/stilra-wm/profile/src/trace.rs:174`
- **Verification** · Test array then scalar, scalar then array, repeated arrays and a single canonical trace key.

**M49-02** · Investigate

Out-of-range whole floats saturate on integer conversion while mixed numeric comparison can merge distinct large timestamps. Nonfinite values can also violate sort assumptions.

- **Source** · `libs/support/json/src/value.rs:233`, `libs/support/json/src/num.rs:62`, `packages/stilra-wm/profile/src/gpu_clients/mod.rs:108`
- **Verification** · Compare exact integers, rounded floats around 2^53 and 2^63, and nonfinite timestamps through the GPU timeline.

**M49-03** · Investigate

The key cache retains the first 4096 names per thread regardless of size. Warm repeated-key benchmarks miss high-cardinality and retained memory costs.

- **Source** · `libs/support/json/src/key.rs:21`, `libs/support/json/benches/json.rs:30`
- **Verification** · Measure cold and warm parsing with recurring event keys before and after unique path keys. Compare lazy event parsing and whole-document parsing.

#### Log lifecycle · update

**M50-01** · Investigate

Crash handling and explicit flush can wait indefinitely behind a blocked stderr or filesystem writer. Holding the stderr lock during a flush can also prevent the writer from acknowledging it.

- **Source** · `libs/support/log/src/lib.rs:312`, `libs/support/log/src/sink.rs:121`
- **Verification** · Run an isolated subprocess with a stalled diagnostic stream and verify bounded teardown and visible loss reporting.

**M50-02** · Partially mitigated · raw descriptor race remains open

`c9af24c0d` [serializes structured writes and checks for file growth](../libs/support/log/src/rotation.rs) before publication and again before truncation. The marked append test preserves a write during copying, earlier retained evidence and continued use of the inherited descriptor. A raw stdout or stderr write between the final length check and truncation can still be lost.

App writers do not take the rotation lock. Output appended between the tail copy and truncation can disappear from both files.

- **Source** · `libs/support/log/src/rotation.rs:67`, `libs/support/log/src/app.rs:17`
- **Verification** · Interleave a marked append with rotation and inspect active and retained logs. Preserve the running writer's open descriptor.

**M50-03** · Investigate

Application launch scans every output log and can synchronously perform unrelated rotation work.

- **Source** · `libs/support/log/src/app.rs:17`, `libs/services/desktop/src/launch.rs:318`
- **Verification** · Compare launch latency with small, large and overdue log directories while preserving idle cleanup.

**M50-04** · Investigate

An optimized build stamped from a packed branch can retain an earlier revision when the branch moves to a newly created loose reference.

- **Source** · `libs/support/log/build.rs:16`
- **Verification** · Compare a packed checkout, a subsequent branch update, detached HEAD and an explicit build stamp. Preserve cheap development builds.

#### Performance scoring · update

**M51-01** · Investigate

A second score with the same area, key and peer overwrites the first in one capture. A missing client label can therefore make rankings depend on event order.

- **Source** · `libs/support/score/src/entry.rs:80`, `packages/stilra-wm/profile/src/scores.rs:92`
- **Verification** · Reverse repeated client and route metrics and compare rows and totals against expected aggregation. See M20-01.

**M51-02** · Investigate

Gauge coverage uses a permissive path scanner that can return a partial set on malformed output. Later unclassified metrics may escape the check.

- **Source** · `libs/support/score/src/paths.rs:56`, `packages/stilra-wm/profile-report/src/scored.rs:10`
- **Verification** · Validate complete writer output with an independent parser, then introduce an unknown key after a damaged field. Preserve the lightweight score library boundary.

#### Compositor test transport · update

**M52-01** · Investigate

A partial trailing RGB code is discarded and generic frame records do not validate byte counts against dimensions. The current journey code reader requests the exact length.

- **Source** · `libs/support/wm-control/src/codes.rs:93`, `libs/support/wm-control/src/wire/records.rs:24`, `libs/support/journey/src/remote.rs:120`
- **Verification** · Add malformed size and trailing-byte controls alongside the successful round trip. Keep the existing frame-file path distinct from generic serialization.

#### Profiling measurements · update

**M53-01** · Investigate

The profile lane benchmark uses four KiB per resident page and reports zero on read failure. Saturating deltas also erase decreases.

- **Source** · `libs/support/trace/benches/profile_lane.rs:22`
- **Verification** · Compare a known page count at multiple page sizes, unavailable statm data and falling RSS. Keep allocator counters distinct.

**M53-02** · Investigate

Failed startup mark writes are ignored after marking a phase as seen. Partial phase data may look like an ordinary short run.

- **Source** · `libs/support/trace/src/profile/startup.rs:13`, `tools/bench/src/stress/startup/phase.rs:36`
- **Verification** · Simulate an unavailable mark file or failed append and require explicit coverage before comparing startup phases.

## Findings at the stopping point

The audit stopped by request after the following additional reviews. The remaining files and proposed checks are open.

### Libraries and shared services at close

#### Icon cache · final review

**L185** · Investigate

Simultaneous icon writers can each merge an older pack and overwrite the other batch. Unit tests publish synchronously, unlike production.

- **Source** · `libs/toolkit/icons/src/disk.rs:224–237`, `libs/toolkit/icons/src/disk.rs:261–280`
- **Verification** · Pause two writers after reading the same generation, publish both and check reopened entries and shutdown.

**L186** · Investigate

Replacing an icon between decoding and cache insertion can pair old pixels with metadata from the new file.

- **Source** · `libs/toolkit/icons/src/resolver.rs:188–192`, `libs/toolkit/icons/src/disk/entry.rs:37–43`
- **Verification** · Replace the source before insertion and verify a reopened lookup does not accept old pixels as current.

#### SVG rendering · final review

**L187** · Confirmed

The outer SVG discards its own opacity, display and clipping properties when rendering children, unlike an equivalent wrapping group.

- **Source** · `libs/toolkit/svg/src/lib.rs:56–59`, `libs/toolkit/svg/src/render.rs:132–153`
- **Verification** · Compare root and group opacity on overlapping shapes and check hidden and clipped roots.

#### SVG clipping · final review

**L188** · Investigate

Combining child masks by maximum coverage can leave a seam where adjacent shapes cover complementary fractions of one pixel.

- **Source** · `libs/toolkit/svg/src/render/clip.rs:41–63`
- **Verification** · Compare neighboring clip rectangles with one combined rectangle at fractional offsets, including an overlapping control.

#### SVG styles · final review

**L189** · Confirmed

Matching stylesheet rules are applied only in source order. More specific declarations can lose to later generic selectors and important markers are discarded.

- **Source** · `libs/toolkit/svg/src/css.rs:81–90`, `libs/toolkit/svg/src/css.rs:110–118`, `libs/toolkit/svg/src/style.rs:87–99`
- **Verification** · Compare tag, class and combined selectors with inline and important declarations for ordinary fill and gradient stops.

#### SVG strokes · final review

**L190** · Confirmed

A square stroke cap is explicitly rendered as a flat butt cap, omitting the half-width endpoint extension.

- **Source** · `libs/toolkit/svg/src/style.rs:174–178`, `libs/toolkit/raster/src/stroke.rs:9–12`
- **Verification** · Check endpoint pixels for horizontal and diagonal strokes using square, butt and round caps.

#### SVG gradients · final review

**L191** · Confirmed

Object-relative gradients use curve control points as bounds, which can extend far beyond the visible Bézier curve and shift its colors.

- **Source** · `libs/toolkit/svg/src/geometry.rs:41–69`, `libs/toolkit/svg/src/gradient.rs:75–87`
- **Verification** · Compare a quadratic reaching y=10 with a control at y=20 against an explicitly mapped gradient, then test cubic and transformed curves.

#### SVG transforms · final review

**L192** · Confirmed

Nonuniform transforms use an area-based average for stroke width, changing horizontal and vertical line thickness by the same amount.

- **Source** · `libs/toolkit/svg/src/transform.rs:69–70`, `libs/toolkit/svg/src/render.rs:271–282`
- **Verification** · Stretch horizontal and vertical lines by two horizontally and compare thickness with transformed outlines, including a rotation control.

#### UI documentation · final review

**L193** · Confirmed

The UI and UI core both advertise a timed feature missing from their manifests. The widget overview also describes stateful components as stateless.

- **Source** · `libs/toolkit/ui/src/lib.rs:1–6`, `libs/toolkit/ui-core/src/lib.rs:1–6`, `libs/toolkit/ui/src/widgets/mod.rs:1–4`
- **Verification** · Check published feature names against both manifests and identify actual timing and interaction owners.

#### UI tests · final review

**L194** · Confirmed

Selection and font fallback tests depend on host fonts and may silently skip. The fallback wake test does not verify the missing glyph became drawable.

- **Source** · `libs/toolkit/ui/tests/fonts_ready.rs:10–39`, `libs/toolkit/ui/tests/text_selection.rs:10–17`, `libs/toolkit/ui-core/src/text/mod.rs:139–147`
- **Verification** · Use fixed font fixtures for editing and controlled fallback, then compare actual label pixels before and after the wake.

#### Picker list · final review

**L195** · Confirmed

The picker documents a missing visible-row setter and can accept a click one pixel below the painted viewport during fractional-row scrolling.

- **Source** · `libs/toolkit/ui/src/widgets/picker.rs:10–15`, `libs/toolkit/ui/src/widgets/picker.rs:55–80`, `libs/toolkit/ui/src/widgets/scroll_window.rs:99–106`
- **Verification** · Compile the example against the real API and compare hit rows with the visible clip at every offset, including one pixel of scroll.

### Applications and compositor at close

#### Scaling · final review

**P169** · Confirmed

The downscale damage test examines only reported pixels, so omitted changes outside that rectangle escape detection.

- **Source** · `packages/stilra-wm/main/src/commit/scaled/downscale/tests.rs:26–78`
- **Verification** · Compare changed taps across entire small outputs independently. Verify an empty damage result fails.

**P170** · Investigate

Separable bilinear sampling floors both axes while transformed sampling rounds once. Channel values can differ by two, enough to cross the alpha threshold for outlines. Visible impact remains unverified.

- **Source** · `packages/stilra-wm/output/src/scale/bilinear.rs:69–82`, `packages/stilra-wm/output/src/scale/resample.rs:169–194`, `packages/stilra-wm/main/src/render/outline.rs:128–137`
- **Verification** · Compare equivalent transformed and normal crops of a 2×2 channel [14,27;14,19] at one eighth offset on both axes with a scalar reference. Check for 14 versus 16.

#### Displays · final review

**P171** · Confirmed

A live change to a monitor block also freezes values inherited from its current connector. Moving the monitor to a differently configured port can preserve the old scale even after settings are reapplied.

- **Source** · `packages/stilra-wm/main/src/output/settings.rs:48–74`, `packages/stilra-wm/core/src/config/named_output.rs:110–148`, `docs/usage/monitors.md:7–19`
- **Verification** · Give two connectors different scales and the serial block only a position. Change position live, then resolve the same serial on the other connector and compare against a position-only config edit.

**P172** · Investigate

A failed output --persist command can already have changed the live desktop. The error reports only the save failure.

- **Source** · `packages/stilra-wm/ctl/src/output.rs:142–176`, `packages/stilra-wm/main/src/ctl/live_output.rs:50–61`
- **Verification** · Check missing config and write failure after a live scale change. Verify chosen partial-success or rollback behavior, error text and status after reload.

### Measurements and journeys at close

#### Profiler export · final review

**M54-01** · Investigate

Forwarding discards individual enumeration and send errors. A later successful synchronization can obscure a component that never received the dump command.

- **Source** · `libs/support/trace/src/profile/control.rs:191`, `packages/stilra-wm/main/src/profile.rs:164`
- **Verification** · Simulate one unavailable component and a failed send. Compare expected participants with actual captures and preserve successful components.

**M54-02** · Investigate

Kernel samples accumulate across row eviction while the row count describes retained samples. Running time also continues to advance after stopping.

- **Source** · `libs/support/trace/src/profile/cpu.rs:177`, `libs/support/trace/src/profile/cpu.rs:311`, `libs/support/trace/src/profile/cpu/export.rs:115`
- **Verification** · Force eviction of kernel-heavy rows and compare retained and cumulative totals. Read statistics twice after stopping.

**M54-03** · Investigate

Sampler startup failures can leave a permanent starting status. Missing thread accounting is exported as zero, including after the drain thread exits.

- **Source** · `libs/support/trace/src/profile/cpu.rs:109`, `libs/support/trace/src/profile/cpu/export.rs:10`
- **Verification** · Inject launch failure and missing thread statistics. Distinguish disabled, failed, stopped and measured-zero states.

**M54-04** · Investigate

CPU export holds the sample store while reading thread and mapping details. Separate mapping scans can disagree and path-only grouping can span unrelated load ranges.

- **Source** · `libs/support/trace/src/profile/cpu/export.rs:117`, `libs/support/trace/src/profile/heap.rs:145`, `libs/support/trace/src/profile/modules.rs:148`
- **Verification** · Compare duplicate mappings and a disappearing module during export. Measure sampler stalls and preserve evidence of unresolved addresses.

**M54-05** · Investigate

Exit capture evicts prior evidence before the new tail is successfully published, and cleanup errors are silently discarded.

- **Source** · `libs/support/trace/src/profile/exit.rs:104`
- **Verification** · Fill an isolated capture directory, fail the next publication and verify retention and explicit failure reporting.

#### Trace storage · final review

**M55-01** · Investigate

Deferred snapshots read worker lanes after capturing loss totals. Wrapping a lane or starting a new recording before completion can omit earlier events without a corresponding loss count.

- **Source** · `libs/support/trace/src/profile/recorder/pending.rs:118`, `libs/support/trace/src/profile/recorder.rs:188`, `packages/stilra-wm/main/src/profile/dump.rs:78`
- **Verification** · Hold a pending dump, wrap one shared lane or restart, then compare event identities and loss with an immediate snapshot. Check actual command serialization.

**M55-02** · Investigate

Freezing a packed lane replaces the current store with an empty one. Reported reservation can change to wide-slot sizing despite retained packed storage.

- **Source** · `libs/support/trace/src/profile/recorder/bytes.rs:15`, `libs/support/trace/src/profile/recorder/lane.rs:116`, `libs/support/trace/src/profile/recorder/lane/store.rs:76`
- **Verification** · Compare capacity, occupied bytes and actual mappings before and after a freeze, an empty interval and the next sample.

**M55-03** · Investigate

A live tail is appended before older frozen chunks, so stable timestamp sorting can reverse capture order for tied events. Wrapped buffers also need a chronological tie policy.

- **Source** · `libs/support/trace/src/profile/recorder/pending/merge.rs:27`, `libs/support/trace/src/profile/recorder/pending.rs:131`
- **Verification** · Record equal timestamps before and after a freeze or wrap. Compare event order in deferred, immediate and stopped snapshots.

**M55-04** · Investigate

A cutoff beyond the recording end can produce an empty snapshot whose reported start is later than its end.

- **Source** · `libs/support/trace/src/profile/recorder/snapshot.rs:77`, `libs/support/trace/src/profile/recorder/pending.rs:238`
- **Verification** · Use a cutoff before, at and after the endpoint on a stopped capture and compare with a live rolling request.

#### Recording storage · final review

**M56-01** · Code evidence

A failed segment write drains queued blocks without advancing dropped sample counts. The reported recording loss can remain zero.

- **Source** · `libs/support/trace/src/profile/recorder/session.rs:247`, `libs/support/trace/src/profile/recorder/request.rs:40`
- **Verification** · Inject an isolated write failure and check block retention or explicit loss in the status, archive and resulting report.

**M56-02** · Investigate

Failed reads, decodes and links can silently remove segments before the index is written, making incomplete exports appear complete.

- **Source** · `libs/support/trace/src/profile/recorder/session/dump.rs:85`, `libs/support/trace/src/profile/recorder/session/status.rs:94`, `packages/stilra-wm/main/src/profile/dump.rs:178`
- **Verification** · Force one missing segment during export and compare expected names, indexed bytes and reported omissions. See M17-01.

**M56-03** · Investigate

Pruning subtracts bytes even when file removal fails. A failed marker write can leave exported retention history stale.

- **Source** · `libs/support/trace/src/profile/recorder/session/dump.rs:13`
- **Verification** · Fail removal and marker publication separately. Compare the retained files, status counters and offline history.

**M56-04** · Investigate

Cleanup recognizes old session directories from a broad prefix and trailing process number, which can include unrelated lookalike names.

- **Source** · `libs/support/trace/src/profile/recorder/session.rs:101`
- **Verification** · Use disposable old directories with valid and invalid session names, retained evidence and live process identities.
