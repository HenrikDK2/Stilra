#!/bin/sh
# Fixed executable for the session startup tests; tests never rewrite this file.
case ${STILRA_BENCH_TEST_WM_MODE-} in
    ready)
        printf 'wm-test\n'
        ;;
    early-exit)
        printf 'fatal: fixture startup failed\n' >&2
        exit 23
        ;;
    *)
        printf 'unknown session fixture mode\n' >&2
        exit 64
        ;;
esac
