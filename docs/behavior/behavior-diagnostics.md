# Diagnostics

- Session components log to stderr and `$XDG_STATE_HOME/stilra/logs` (default `~/.local/state/stilra/logs`); `STILRA_LOG_DIR` overrides it. The NixOS greeter uses `/var/lib/stilra-greeter/logs`. Standalone and one-shot commands use stderr only.
- Keep current component logs and two rotations of 2 MiB. Combine launched app output in `apps/<app-id>.log`, rotated at launch; the open file remains writable. Record commands, PIDs and exit results.
- Include wall and monotonic timestamps, PID, severity, component and category. `STILRA_LOG` filters by level, component or category (category wins); default `info`.
- Report lifecycle events, failures, fallbacks and state transitions. Treat expected shutdowns and device removals as informational. Aggregate recurring warnings and distinguish CPU, GPU and presentation timing. Count dropped records without blocking critical paths.
- Fatal failures produce local crash reports with build information, backtrace and up to 64 recent process records; print the path. One-shot commands are exempt.
- `stilra-logs` (`just logs`): inspect, filter (`--component`, `--level`, `--since`) and `--follow` logs across rotation. `--problems` summarizes warnings/errors from the latest session; `--bundle FILE.tar.gz` packages local logs, crashes and system information.
- `stilra-profile`: capture, analyze and compare recordings, validate regressions and optionally sample stacks with `--perf`. See [profiling](../performance/profiling.md).
