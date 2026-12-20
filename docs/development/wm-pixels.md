# Verify WM pixels

The `wm-pixels` job of [CI](../../.github/workflows/ci.yml) runs on `staging` pushes and manual dispatch. For CI-only work, use the Actions summary and, after a failure, download the `wm-pixels-<sha>` artifact for the exact revision under review. Check the renderer in the logs and revision in `environment.txt`.

## Diagnose a mismatch

In each `comparisons/run-*/<case>/`, compare `expected.png` and `actual.png`. Magenta in `diff.png` marks any difference, including alpha. `report.json` identifies the count, first coordinate and expected and actual BGRA bytes. Inspect the first failing case in the log before interpreting missing later captures. A skipped renderer, incomplete run or disagreement between runs fails verification.

The [scenes](../../packages/stilra-wm/main/src/render/gpu/propagation/tests/pixels.rs) use fixed geometry and synthetic content. CPU references check overlap, clipping and exposed colors. At 1.15× scale, window glass follows wallpaper changes behind an opaque app while ignoring its changing white capsule. Switching to live blur reveals the capsule. Gaps between blurred segments keep sharp edges. Disjoint rectangles need no split buffers. Overlaps reuse two bounded lists. Fading panels reuse partition buffers per render thread, releasing lists above 256 rectangles after drawing. The others compare retained frames against fresh renders after damage, blur, visibility, outline, animation or stacking changes. A deliberately omitted invalidation must produce a difference.

For new scenarios, supply an independent expected result where possible, prove a visible change, call `assert_pixels` and register the case and dimensions in the [runner](../../tools/dev/src/checks/wm_pixels/mod.rs). Never regenerate expectations from the candidate. Keep exact comparisons and review intended visual changes with the owner. Shared rendering defects can affect both GPU passes. These checks cannot establish physical display behavior.

Run `bin/run cargo test -p stilra-wm --test unit place_tests` for subsurfaces.
Parent commits apply sibling order and move descendants together, including across fences.
Destroying a subsurface detaches it immediately. Reusing it in the same batch, even across workspaces, must leave the previous parent’s queued commits able to finish.

## Reproduce

CI uses `nix develop .#ci` for both the comparisons and the full WM library tests. The [command measurements](ci-performance.md) include shell setup. To reproduce the comparisons, enter that shell and use a fresh output directory.

```bash
icds=("$WM_APPS_MESA"/share/vulkan/icd.d/lvp_icd*.json)
export VK_DRIVER_FILES="${icds[0]}" VK_LOADER_LAYERS_DISABLE='*'
export LP_NUM_THREADS=1
tools/scripts/dev/stilra-dev wm-pixels "$(mktemp -d)"
```
