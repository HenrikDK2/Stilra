# CPU cap

Agents share one cap: `bin/cpu-cap` sets `CPUQuota=1280%` (80% of 16 cores) on `app.slice` and `stilra.slice`, now and through drop-ins in `~/.config/systemd/user/`. It only ever sets that value, is idempotent, and exits 1 unless `app.slice` `cpu.max` reads `1280000 100000`. `bin/run` runs it first whenever `app.slice` reads anything else, so each agent build re-applies it.

`bin/run` checks the cgroup and its parents for a `cpu.max` quota. If none is set it reruns itself under `systemd-run --user --scope --slice=stilra.slice`, whose unit `bin/stilra.slice` (`CPUQuota=1280%`) it installs into `~/.config/systemd/user/` when missing or changed. Without `systemd-run` it exits 127 instead of running uncapped.

Agents are denied `systemctl`, `systemd-run`, `/sys/fs/cgroup`, `systemd/user` paths, and `~/.config/systemd` edits in `.opencode/opencode.jsonc`, so they cannot lift the cap.
