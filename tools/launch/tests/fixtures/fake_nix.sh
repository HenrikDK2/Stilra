#!/bin/sh
# Stand-in for `nix` and `prep`: optionally ignores SIGTERM (inherited across exec), then runs
# the fixture binary with this script's own path as argv[0].
name=${0##*/}
if [ "${DEV_TEST_MODE:-}" = ignore-term ] || { [ "${DEV_TEST_MODE:-}" = prep-ignore-term ] && [ "$name" = prep ]; }; then
  trap '' TERM
fi
exec "${DEV_TEST_FIXTURE:?}" "$0" "$@"
