# Panel stress

`just bench-stress` mixed runs report CPU and wakeups per phase for the panel, beside the compositor. Wakeups are voluntary context switches from procfs, so threads that exit mid-phase can lower them.

## Feed the panel services

```sh
just bench-stress --panel-services
just stress HEAD --runs 1 -- --panel-services
```

The flag starts private system and session buses with `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind) before the compositor. A driver calls fixture hooks every few seconds: scan strengths, battery changes, track changes and play/pause. BlueZ serves only its initial state.

The report adds rows for both buses and `panel-fixtures`. Fixture CPU is test harness work, not product cost. Compare only runs with matching flags.

Use it with the mixed run and `--rounds` above zero. Hidden, desktop-only and focus-only runs reject it. The recipe builds the fixtures only when requested.
