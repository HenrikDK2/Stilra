# Agent tool use

Codex rollout JSONL under `~/.codex/sessions/2026/12/{04,05}/`. Sample: 14 project worktrees, including active slices at extraction. Main, other projects and this audit excluded. Read only tool metadata, command strings, task directory basename, timestamps and durations. No transcript text or command output retained.

Each cell is calls / wall seconds. Classify each completed command record by the first matching kind below in this order: gate, bench, flow, test, clippy/lint, build, sleep, read, search, git, other. A mixed command carries one duration. Count outer tool invocations separately from nested commands. Waits are paired wait or poll-only tool timestamps, overlapping command durations. Nix is an overlapping label for commands containing `nix develop`; its seconds include their payload.

| Slice | Outer calls | Read | Search | Git | Build | Clippy/lint | Flow | Test | Bench | Gate | Other | Nix | Wait/poll |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| panel-finish | 163 | 74/19.76 | 3/0 | 2/0 | 1/19.73 | 12/64.69 | 18/105.78 | 0/0 | 15/273.14 | 0/0 | 1/0.03 | 45/483.10 | 3/10.09 |
| s2-icc-software | 551 | 212/9.19 | 11/0 | 11/4.66 | 7/712.74 | 1/0 | 0/0 | 0/0 | 81/5244.26 | 7/1686.94 | 20/1106.66 | 35/8763.45 | 183/5404.79 |
| s2-vulkan-costs | 181 | 77/3.37 | 5/0 | 5/2.85 | 6/323.86 | 2/30.62 | 1/113.12 | 0/0 | 26/93.82 | 1/147.55 | 9/7787.71 | 24/8499.52 | 58/3289.37 |
| theme-unify | 214 | 103/52.47 | 19/44.75 | 6/38.55 | 0/0 | 4/336.34 | 18/574.27 | 0/0 | 0/0 | 4/1194.99 | 23/349.13 | 25/2477.14 | 37/548.85 |
| s2-wide-cold-frame | 183 | 91/15.85 | 5/0.48 | 2/0 | 9/461.19 | 0/0 | 4/521.70 | 0/0 | 53/1224.11 | 1/503.30 | 3/0.69 | 28/2725.74 | 18/784.01 |
| files-s9 | 99 | 35/24.41 | 11/6.31 | 3/4.63 | 0/0 | 2/13.91 | 5/23.60 | 0/0 | 13/339.62 | 1/491.26 | 22/0 | 24/903.74 | 13/436.56 |
| files-s11 | 107 | 44/15.49 | 1/0 | 3/5.34 | 1/0 | 5/57.15 | 3/330.19 | 0/0 | 9/57.22 | 1/408.24 | 1/6.56 | 18/880.04 | 23/392.18 |
| greeter-design | 88 | 48/25.67 | 6/0 | 4/26.43 | 1/138.07 | 2/23.17 | 7/329.35 | 0/0 | 0/0 | 1/506.24 | 2/0 | 12/1037.43 | 15/373.95 |
| tool-speed-3 | 144 | 67/7.43 | 8/3.75 | 7/1.16 | 0/0 | 3/9.92 | 6/298.74 | 0/0 | 3/0 | 2/564.50 | 11/975.15 | 22/1855.59 | 29/949.15 |
| tool-warmstart | 41 | 21/1.62 | 4/0 | 2/10.71 | 1/24.90 | 0/0 | 2/0 | 0/0 | 0/0 | 0/0 | 0/0 | 3/35.61 | 2/1.61 |
| tool-inner-loop | 31 | 16/1.18 | 4/0 | 0/0 | 0/0 | 0/0 | 5/161.74 | 0/0 | 0/0 | 0/0 | 0/0 | 5/162.92 | 1/0.06 |
| tool-lint | 6 | 5/0 | 1/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 |
| tool-flow-overhead | 11 | 7/0 | 1/0 | 0/0 | 0/0 | 0/0 | 2/0 | 1/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 |
| tool-bench-2 | 7 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 7/8.73 | 0/0 | 0/0 | 1/0 | 0/0 |
| Total | 1826 | 800/176.44 | 79/55.29 | 45/94.33 | 26/1680.48 | 31/535.80 | 71/2458.50 | 1/0 | 207/7240.91 | 18/5503.00 | 92/10225.93 | 242/27824.28 | 382/12190.61 |

| Overlapping proxy | Calls / wall s | Interpretation |
|---|---:|---|
| Gate without another recognized verify command | 12/4527.35 | Skip worker gates that the lead repeats. Six mixed gate commands account for another 975.65 s including their payload. |
| Same read command or range in one unchanged stretch | 80/7.16 | Keep findings in context. Edits and potential shell mutations reset the match. |
| Same passing verify command in one unchanged stretch | 0/0 | Exact match misses changed flags and equivalent recipes. |
| Identical command retried after failure | 2/3.13 | Fix the cause before retrying. Changed commands may be recoveries too. |
| Broad file listing or whole-file cat | 35/5.86; 97/6.88 | Raw patterns include targeted listings and required whole reads. |
| Verify before first recorded patch | 89/3145.16 | Includes required baselines and edits made via shell. |
| Waits under one second; shell sleeps | 27/1.84; 0/0 | Fast polls are only candidates. Keep waits that deliver work. |

Rereads by slice (calls / wall s): panel-finish 4/1.13, s2-icc-software 47/5.41, s2-vulkan-costs 12/0, s2-wide-cold-frame 7/0, files-s11 2/0, greeter-design 1/0, tool-speed-3 3/0.61, tool-warmstart 1/0, tool-inner-loop 3/0. Exact retries: s2-icc-software 1/0, files-s11 1/3.13. Unlisted slices had zero matches for that proxy.

The 12 gate-only candidates account for 0.9% of 1,370 command records and 16.2% of their 27,970.68 wall seconds. This is potential savings when the lead repeats the gate, including command setup. Rollouts cannot prove gate duplication across worktrees or identify every unnecessary read. Keep broad-read and pre-edit totals as diagnostics. Reclaim up to 75 minutes in a comparable batch by following the lead-gate split. Use the 60-call target to reduce read and wait calls without skipping required work.

Codex uses the trusted project config for tool switches, output cap, compaction and the shared Bash guard. Keep approval and sandbox policy with the host because worktree permissions and cache paths vary. Use AGENTS.md as startup instructions. Keep duplicate-check decisions in the Work loop since the same command can be valid after inputs change or at the lead gate. Use flow-list to find candidates by registered name or source module, then verify coverage from the assertions. [Codex hooks](https://learn.chatgpt.com/docs/hooks)
