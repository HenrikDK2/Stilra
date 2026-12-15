#!/bin/sh
set -eu

case "$1" in
    _worker)
        test "$TMPDIR" = "$HOME"
        printf '%s' "${STILRA_PROFILE_DIAGNOSTICS:-}" > "$HOME/diagnostics"
        echo "$$" > "$HOME/worker.pid"
        printf '%s\n' "$*" > "$HOME/arguments"
        mkdir -p "$XDG_STATE_HOME/stilra/profiles/fixture"
        echo partial > "$XDG_STATE_HOME/stilra/profiles/fixture/samples.jsonl"
        case "$COLLECTOR_TEST_WORKER" in
            ready)
                printf '%s\n' "$XDG_STATE_HOME/stilra/profiles/fixture"
                while [ ! -e "$HOME/stopped" ]; do sleep 0.01; done
                ;;
            timeout)
                "$TEST_BINARY" --exact collector::tests::helper_fixture --nocapture >/dev/null 2>&1 &
                echo "$!" > "$HOME/helper.pid"
                while [ ! -e "$HOME/detached.pid" ]; do sleep 0.01; done
                sleep 30
                ;;
            eof0|eof7)
                sleep 30 &
                echo "$!" > "$HOME/helper.pid"
                exit "${COLLECTOR_TEST_WORKER#eof}"
                ;;
            invalid) printf '/tmp\n'; sleep 30 ;;
            *) exit 9 ;;
        esac
        ;;
    stop)
        printf '%s' "${STILRA_PROFILE_DIAGNOSTICS:-}" > "$HOME/stop-diagnostics"
        echo "$$" > "$HOME/stop.pid"
        case "$COLLECTOR_TEST_STOP" in
            ready) touch "$HOME/stopped" ;;
            timeout) sleep 30 ;;
            failure) exit 7 ;;
            *) exit 9 ;;
        esac
        ;;
    *) exit 9 ;;
esac
