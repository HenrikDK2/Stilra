#!/usr/bin/env bash
set -euo pipefail
printf '%s\n%s\n' "$PWD" "$CARGO_TARGET_DIR" >>"$SEED_CARGO_LOG"
[[ ${SEED_CARGO_STATUS:-0} = 0 ]] || exit "$SEED_CARGO_STATUS"
mkdir -p "$CARGO_TARGET_DIR/debug"
ln -sf "$SEED_TEST_TOOL" "$CARGO_TARGET_DIR/debug/stilra-launch"
