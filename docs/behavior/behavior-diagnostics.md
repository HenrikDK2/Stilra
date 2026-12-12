# Diagnostics

- Session: stderr + `$XDG_STATE_HOME/stilra/logs` (default `~/.local/state/stilra/logs`, override `STILRA_LOG_DIR`). NixOS greeter `/var/lib/stilra-greeter/logs`. Standalone/one-shot stderr only.
- Current logs + two 2 MiB rotations. App output `apps/<app-id>.log`, rotate at launch, open file stays writable. Record commands/PIDs/exits.
- Include wall and monotonic timestamps, PID, severity, component and category. `STILRA_LOG` filters by level, component or category (category wins); default `info`.
- Log lifecycle/failures/fallbacks/transitions. Expected shutdown/device removal = info. Aggregate repeat warnings; separate CPU/GPU/presentation timing. Count drops without blocking critical paths.
- Fatal failures produce local crash reports with build information, backtrace and up to 64 recent process records; print the path. One-shot commands are exempt.
- Plain logs, any pager. Session startup deletes logs/app output/crashes unwritten for 7 days.

## Issue report
- One writer for report key (`Mod+Shift+F11`, action `report`), `stilra report`, crash/profiler. `~/stilra-report-YYYY-MM-DD-HH.MM.zip` local time, same minute suffix `-2`, `-3`; private (0600), uncompressed, atomic (partial never `.zip`).
- Content: `report.txt` (kind manual/crash/profile, time, build version and commit, OS, kernel, CPU, memory, GPU ids and driver, renderer, monitors, HDR state), `logs/*.log*` of the current session only (from the newest `stilra-session` start, identical rows kept once with a count; crash logs written in it included), `config/` (`config`, `config.managed`, `config.local`). Profile zips add the recording under `recording/`.
- Never in a report: screenshots, traces (outside a profile zip), prompts, clipboard, keys, tokens, password prompts, per-app output, older logs, window titles. Names containing key/token/secret/password/clipboard/credential/cookie/prompt are skipped wherever found. System facts come from `/proc`, `/sys` and `/etc` only; no program is run.
- The key and `stilra report` write the zip inside the compositor (full HDR report); a notification announces the key's result, `stilra report` prints the path and, with no compositor reachable, writes the zip itself from the last saved HDR report. `stilra report --crash` (run by `stilra-session`) and `stilra report --profile DIR` (run by `stilra-profile`) write it outside the compositor, taking its facts when it answers.
- `stilra-profile`: capture, analyze and compare recordings, validate regressions and optionally sample stacks with `--perf`. See [profiling](../performance/profiling.md).
