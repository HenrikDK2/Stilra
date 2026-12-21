#!/bin/sh
PATH=${FIXTURE_TOOLS:+$FIXTURE_TOOLS:}${PATH-}
# Fixed executable: publication tests never rewrite a running fixture.
if [ -n "${SESSION_PUBLICATION_MARKER:-}" ]; then
  printf 'started\n' >"$SESSION_PUBLICATION_MARKER"
fi
if [ -n "${SESSION_PUBLICATION_PID_FILE:-}" ]; then
  printf '%s\n' "$$" >"$SESSION_PUBLICATION_PID_FILE"
fi
if [ "${SESSION_PUBLICATION_FAIL_STATE:-}" = 1 ]; then
  mkdir "$XDG_RUNTIME_DIR/process.json" || exit 1
fi
if [ "${SESSION_DUMP_FIXTURE:-}" = 1 ]; then
  # Answer USR1 like the compositor: rename a finished PPM into place. The ready line below
  # invites the signal, so the trap comes first.
  trap 'printf "P3 1 1 255 0 0 0\n" >"$XDG_RUNTIME_DIR/f.tmp"; mv "$XDG_RUNTIME_DIR/f.tmp" "$XDG_RUNTIME_DIR/frame.ppm"' USR1
fi
printf 'wm-session\n'
if [ "${SESSION_PUBLICATION_EXIT_AFTER_READY:-}" = 1 ]; then
  exit 0
fi
if [ "${SESSION_DUMP_FIXTURE:-}" = 1 ]; then
  while :; do sleep 0.05; done
fi
exec sleep 30
