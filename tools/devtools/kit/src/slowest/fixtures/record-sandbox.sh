#!/bin/sh
set -eu
case "$*" in
    *" nextest list "*)
        printf '%s\n' '{"rust-suites":{"pkg::journeys":{"status":"listed","testcases":{"first":{"ignored":false,"filter-match":{"status":"matches"}},"second":{"ignored":false,"filter-match":{"status":"matches"}}}}}}'
        ;;
    *" --no-run "*) ;;
    *)
        one=$8 two=$9
        printf 'PASS [0.200s] pkg::journeys first\n' >"$one"
        cp "$one" "$two"
        printf 'PASS [0.300s] pkg::journeys second\n' >>"$one"
        if [ ! -e incomplete ]; then
            printf 'PASS [0.300s] pkg::journeys second\n' >>"$two"
        fi
        for log in "$one" "$two"; do
            printf 'Summary [0.300s] 2 tests run: 2 passed\n' >>"$log"
        done
        printf '0 0\n'
        ;;
esac
