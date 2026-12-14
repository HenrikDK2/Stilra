#!/usr/bin/env bash
# Fixed stand-in for setup's Nix/dev preparation commands; Cargo runs separately for real.
set -euo pipefail
printf '%s' "${0##*/}" >>"${CLOUD_SETUP_TEST_LOG:?}"
printf ' %s' "$@" >>"$CLOUD_SETUP_TEST_LOG"
printf '\n' >>"$CLOUD_SETUP_TEST_LOG"
