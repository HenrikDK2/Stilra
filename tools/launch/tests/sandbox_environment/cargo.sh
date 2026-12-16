#!/bin/sh
set -eu
PATH=${FIXTURE_TOOLS:+$FIXTURE_TOOLS:}${PATH-}
printf '%s\n' "$*" >>"$SANDBOX_CARGO_COMMAND_LOG"

if [ "$1" = --version ]; then
  printf 'cargo sandbox fixture\n'
  exit 0
fi

[ "$1" = fetch ] || exit 2
if [ "${CARGO_HOME-}" != "${SANDBOX_PREPARE_CARGO_HOME:-$SANDBOX_EXPECTED_CARGO_HOME}" ]; then
  printf 'unexpected Cargo home: %s\n' "${CARGO_HOME-unset}" >&2
  exit 1
fi

printf '%s\n' "$CARGO_HOME" >>"$SANDBOX_CARGO_LOG"
case " $* " in
  *' --offline '*)
    if [ "${SANDBOX_OFFLINE_SIGNAL:-0}" = TERM ]; then
      kill -TERM "$$"
    fi
    status=${SANDBOX_OFFLINE_STATUS:-0}
    [ "$status" = 0 ] || printf 'offline fixture failed\n' >&2
    ;;
  *)
    status=${SANDBOX_ONLINE_STATUS:-0}
    if [ "${SANDBOX_ONLINE_DIAGNOSTIC:-0}" = 1 ]; then
      printf 'online fixture reached\n' >&2
    fi
    ;;
esac
[ "$status" = 0 ] || exit "$status"
for component in src cache index; do
  mkdir -p "$CARGO_HOME/registry/$component"
done
