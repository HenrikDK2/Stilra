# Diagnostics

## Troubleshooting

| Symptom | Start here |
| --- | --- |
| Startup failure | `stilra-session.log` and `wm.log` in the session log directory; `STILRA_LOG=debug` adds detail. |
| Config error | `wm --check-config` reports file/line/column. Invalid startup uses built-in defaults; invalid reload keeps the last working settings. |
| Missing app | Check its configured command, installed program and component settings. |
| Graphics failure | Check the Vulkan driver; `wm --renderer software` selects lavapipe. See [hardware checks](../testing/hardware-test.md). |

## Logs

- Session: stderr + `$XDG_STATE_HOME/stilra/logs` (default `~/.local/state/stilra/logs`, override `STILRA_LOG_DIR`). NixOS greeter `/var/lib/stilra-greeter/logs`. Standalone/one-shot: stderr only.
- Current logs + two 2 MiB rotations. App output `apps/<app-id>.log`: rotate at launch, open file stays writable. Record commands/PIDs/exits.
- Include wall/monotonic timestamps, PID, level, component, category. `STILRA_LOG` filters by level, component or category (category wins); default `info`.
- Log lifecycle/failures/fallbacks/transitions; expected shutdown/device removal at info. Group repeat warnings, separate CPU/GPU/presentation timing, count drops; never block critical paths.
- Fatal failures: local crash report with build info, backtrace, ≤64 recent process records; print path. One-shot commands exempt.
- Plain logs, any pager. On startup delete logs/app output/crash logs unwritten 7 days.

## Issue report

- One writer for report key (`Mod+Shift+F11`, action `report`), `stilra report`, crash/profiler. `~/stilra-report-YYYY-MM-DD-HH.MM.zip` local time, same minute suffix `-2`, `-3`; private (0600), DEFLATE-compressed, atomic (partial never `.zip`).
- `report.txt` includes kind, time, build version and commit, system facts, renderer, shared memory mode, resolution, refresh, scale and HDR reference white. Omit monitor names and saved report text.
- `logs/` keeps current-session timestamps, PIDs, levels and selected status messages from known components. Count repeated rows after filtering. Omit free text, continuation lines, crash details and arbitrary fields. `config/` keeps selected desktop and display switches from `config`, `config.managed` and `config.local`.
- Profile ZIPs add supported recording files under `recording/`, including session segments, native traces and optional perf data. Review these attachments before sharing. Keyboard events use opaque IDs, but older recordings can contain keycodes.
- Never include: screenshots, traces (outside a profile zip), prompts, clipboard, keys, tokens, password prompts, per-app output, older logs, window titles. Names containing key/token/secret/password/clipboard/credential/cookie/prompt are skipped wherever found. System facts only from `/proc`, `/sys`, `/etc`; run no programs.
- Key and `stilra report` write inside compositor (live display facts): key notifies result, command prints path. If compositor unreachable, `stilra report` writes from last saved HDR report. `stilra report --crash` (by `stilra-session`) and `stilra report --profile DIR` (by `stilra-profile`) write outside compositor, taking its facts when it answers.
- `stilra-profile`: capture, analyze and compare recordings, validate regressions and optionally sample stacks with `--perf`. See [profiling](../architecture/profiler.md).
