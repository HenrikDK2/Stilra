#!/usr/bin/env bash
# Only the integration test's child PATH contains this fixture.
set -euo pipefail
[[ ${1-} == develop && ${2-} == . ]]
[[ ! -v CARGO_TARGET_DIR && ! -v STILRA_DEV_ENV ]]
isolated=no
locked=no
while (( $# )); do
    case "$1" in
        -i|--ignore-environment) isolated=yes ;;
        --no-update-lock-file) locked=yes ;;
        --command) shift; break ;;
    esac
    shift
done
[[ $isolated == yes && $locked == yes && $# -gt 0 ]]
printf 'entered target shell: %s\n' "$PWD"
exec "$@"
