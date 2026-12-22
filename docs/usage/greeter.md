# Greeter

The login screen. Enable greetd through [NixOS](nix.md#nixos) for user and session selection.
Failed sign-in retains its error and allows retry in the same greeter.
Failed cancellation requires a fresh connection.

- greetd always restarts, so a crashed greeter returns to the login screen.
- `services.stilra.greeter.users` takes login names (letters, digits, `_`, `.`, `-`);
  anything else fails evaluation.
- Accounts with the same display name also show their login name.
- Passwords use the first Latin layout of `services.xserver.xkb`, else US.
- Messages such as "Touch your security key" show, together, until PAM continues; a
  password already typed still answers its prompt. One just before sign-in succeeds
  stays up for 1.5 seconds; Enter skips the rest.
- The compositor and greeter disable core dumps and process inspection.

## Motion

The login and lock screens share one motion: the clock, then the account card and controls rise
and fade in over 340 ms, a wrong password shakes the field for 380 ms, each typed dot grows in
and success fades the content out over 160 ms. On the login screen the blur clears over the same 160 ms, ending on the sharp frame the desktop starts on. A wallpaper that loads after the first frame fades over the gradient in 250 ms. Typing works from the first frame. With
`animations = off` all of it is immediate; nothing draws once settled.

## Wallpaper

The login screen shows the frame each account's desktop last showed on that output; the next desktop starts on that same picture without a
fade, and the lock screen falls back to it. Slideshows and fades continue normally after.

The desktop sends each finished frame (placement and color applied) to the
`stilra-greeter-backdrop` service, which runs as the greeter user. The service names the
account by the connection's peer credentials, checks the size (at most 8192 pixels per edge
and 8 outputs per account) and replaces the stored raw frame atomically; only the greeter
can read it.

Until an account has published a frame, the greeter reads its wallpaper setting with its own
privileges: `path`, `mode` and `color`, with `@default` or `solid` showing the color and
`wallpaper = off` the default color. It
accepts only regular files owned by that account inside its home (links leading out are
refused) and sources up to 16 megapixels. The lock screen runs as you and follows links.
