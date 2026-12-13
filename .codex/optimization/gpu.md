# GPU and VRAM · cycle 1 preflight

Base `303c0d169a54aacc85c8de7069f05d0af913042a`. No area selected, trials, samples or completed rounds. Consecutive failures remain zero.

`scripts/dev/dev just bench-idle --help` failed at line 32 with `nix: command not found` and line 53 with `exec: nix: cannot execute: Is a directory`. Neither `/dev/dri` nor `/sys/class/drm` exists. No `vulkaninfo` on PATH or ICD directory at `/usr/share/vulkan/icd.d`. A software run could establish CPU costs and pixel equivalence once the shell works. GPU execution, residency and actual presentation require a provisioned hardware runner.

## Ranked hypotheses pending measurement

| Rank | Opportunity and discriminator | Impact | Complexity | Likelihood |
|---|---|---|---|---|
| 1 | Isolate redundant output damage on focus and idle transitions. Compare per-output composed pixels, engine busy time and frames with unchanged pixels. | High | Moderate | Medium |
| 2 | Reduce duplicate uploads during partial updates. Track upload bytes versus true damage under fractional scale, alpha and capture. | High | High | Medium |
| 3 | Retire oversized textures after repeated resize bursts. Check resident bytes after quiet intervals, outstanding fences and cold reuse latency. | Medium | Moderate | Medium |

## Evidence and next steps

- [Sway output.c, afc2d54](https://github.com/swaywm/sway/blob/afc2d54e3cd3fac0b1bfa49b6fe797f8e34b56ee/sway/desktop/output.c#L236-L291) limits scale filter changes to the current output and checks frame need before building state. Test unrelated-output damage separately. Preserve callbacks and captures.
- [Linux DRM usage stats](https://docs.kernel.org/gpu/drm-usage-stats.html) distinguishes resident memory by region from allocated memory. Deduplicate client descriptors per device, track shared allocations separately and normalize engine counter deltas by elapsed time and reported capacity. Mark unsupported counters unavailable.
- [Vulkan memory budget](https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceMemoryBudgetPropertiesEXT.html) provides process heap usage estimates. Pair these with driver residency and allocation lifetimes. Separate host-visible and device-local regions on discrete devices and label unified memory.
- [Bergman et al., SPIN, USENIX ATC 2017](https://www.usenix.org/conference/atc17/technical-sessions/presentation/bergman) combines direct GPU transfers with cached access according to workload. This storage study motivates checking transfer paths by access pattern. Its results cannot predict compositor gains.

Before choosing an area, reconcile the shared ledger with the lead and obtain exclusive measurement access. Profile release idle, window switching, loaded wide composition and repeated resize under identical settings. Coordinate focus and readback stalls with latency and host allocation retention with CPU. Compare exact output and all goal metrics before independent reproduction.
