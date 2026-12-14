#!/usr/bin/env bash
# Forward real Cargo unchanged while recording the launcher regression's invocations.
set -euo pipefail
printf '%s\n' "${1-}" >> "$LAUNCHER_TEST_LOG"
status=0
"$LAUNCHER_TEST_CARGO" "$@" || status=$?
if [[ $status == 0 && ${1-} == build && -n ${LAUNCHER_TEST_MUTATE:-} ]]; then
  printf '\n// concurrent fixture edit\n' >> "$LAUNCHER_TEST_MUTATE"
fi
if [[ $status == 0 && ${1-} == "${LAUNCHER_TEST_SWAP_AFTER:-}" && -f ${LAUNCHER_TEST_SWAP_ONCE:-/missing} ]]; then
  cp -- "$LAUNCHER_TEST_SWAP_SOURCE" "$LAUNCHER_TEST_SWAP_DESTINATION"
  rm -- "$LAUNCHER_TEST_SWAP_ONCE"
fi
exit "$status"
