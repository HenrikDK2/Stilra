#!/bin/sh
# Fixed executable: publication tests never rewrite a running fixture.
if [ -n "${SESSION_PUBLICATION_MARKER:-}" ]; then
  printf 'started\n' >"$SESSION_PUBLICATION_MARKER"
fi
if [ -n "${SESSION_PUBLICATION_PID_FILE:-}" ]; then
  printf '%s\n' "$$" >"$SESSION_PUBLICATION_PID_FILE"
fi
if [ "${SESSION_PUBLICATION_FAIL_STATE:-}" = 1 ]; then
  /bin/mkdir "$XDG_RUNTIME_DIR/process.json" || exit 1
fi
printf 'wm-session\n'
if [ "${SESSION_PUBLICATION_EXIT_AFTER_READY:-}" = 1 ]; then
  exit 0
fi
exec /bin/sleep 30
