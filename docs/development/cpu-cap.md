# CPU cap

`just cpu-cap` sets `CPUQuota=1280%` (80% of 16 cores) on `app.slice` and `stilra.slice`, immediately and through drop-ins in `~/.config/systemd/user/`. It exits 1 unless `app.slice` reports `1280000 100000` in `cpu.max`.

`just run` respects an existing quota on the current cgroup or its ancestors. Otherwise, when user systemd is reachable, it attempts to apply the quota, installs [stilra.slice](../../tools/devtools/stilra.slice) if needed and re-executes under `systemd-run --user --scope --slice=stilra.slice`.

Without user systemd, including many CI environments, `just run` executes directly. The [logging and output limits](devtools.md) still apply. Check the host quota before comparing timings.

Stilra's `.opencode/opencode.jsonc` restricts direct systemd commands, cgroup access and changes to the cap scripts. Use `just cpu-cap` to apply the shared settings.
