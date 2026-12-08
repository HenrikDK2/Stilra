# Desktop journey

## Overview
Use real interactions and observable outcomes; consult case notes for specific coverage.

## Agent quick reference
- `just journey [case...]`: both renderers. `just journey-list [hint]`: list coverage without building.
- `just journey --captures <dir> <case...>`: named frames at default scale and 1/2 for `SCALE_READY`; failures save a diagnostic crop.
- `just frame <ppm|png> [x y w h] [--scale N] [--find RRGGBB] [--out PATH]`: inspect/crop pixels.
- `just break-check <case...> -- <patch>...`: apply/revert product patches; only a journey assertion failure proves regression coverage. Setup failures and panics do not count.
- Runs share locked slots (`JOURNEY_WORKERS`); `JOURNEY_TIMING=N` reports slow steps. Wait for actual interaction, not unrelated timeout-driven frames.
- `scripts/checks/check-journey.py` validates every surface mapping against existing journey steps.

## Case notes
- [Part 1](journey-case-notes-1.md), [part 2](journey-case-notes-2.md).

## Coverage map
- [Part 1](journey-coverage-map-1.md), [part 2](journey-coverage-map-2.md), [part 3](journey-coverage-map-3.md).

## NixOS VM
- [NixOS VM](journey-nixos-vm.md)
