# Session lock

Guarantees of `ext-session-lock-v1` in the compositor and of `stilra-lock --watch`.
Tests: `session_lock::presented_tests`, `session_lock::powered_off_tests`,
`session_lock::isolation_tests`, `kms::timing::lock_tests` and the `lock_watch` status tests.

## Locking

When the current wallpaper is unavailable, a lock screen using a slideshow directory checks up to 1,024 entries and tries the first three sorted image candidates before using the solid color.

- A lock request hides normal content immediately, including drag icons and
  active window or drag-and-drop grabs. Outputs without a mapped lock surface
  show the background color.
- While locked, Wayland clipboard and primary selection offers, `SetSelection`,
  and `Receive` are suppressed (`selection(None)` is offered; selections are
  re-offered on unlock), and client `ext_idle_notification_v1` transitions are
  suppressed until unlock.
- `locked` follows the presentation of the first frame composed after locking:
  a KMS page flip, or a completed headless frame. Commits, vblank-only events
  and flips of older frames do not count. Adding or removing an output during
  the wait requires a later frame. Without outputs, `locked` is immediate.
- While the VT is switched away nothing is presented, so `locked` waits for the
  first flip after return. The session's next visible frame is always locked.
- Unlocking before `locked` is a protocol error. A crash, a protocol error or
  `destroy` before `locked` leaves the session locked for recovery.
- Outputs whose black frame after screen-off was presented (flip complete, not
  merely composed) count as showing the locked scene, and only then may power
  down: they stay powered off, nothing is composed or flipped for them, and
  `locked` is sent without input once every output is dark. Outputs whose black
  frame is composed but not yet flipped, still pending, or that are on, need a locked frame as above. Powering
  an output back on repaints it fully, so the first visible frame is the locked
  scene, never the desktop.
- While locked, a public `lock` request is refused with `finished`, also after
  the owner died. Only the compositor's supervised replacement may take over;
  `stilra-lock --watch` reports the refusal as already locked.
- Locking adds about one composed frame and one refresh before `locked`.

## Suspend readiness

- The lock screen prints `drawn` only for a frame committed after `locked`.
  `stilra-lock --watch` then releases logind's sleep delay.
- During supervised recovery the compositor reports `D` only once the locked
  scene was presented and a replacement lock surface is mapped.
- Without either within logind's `InhibitDelayMaxSec`, logind suspends anyway.
  The compositor does not lock by itself on `PrepareForSleep`.
