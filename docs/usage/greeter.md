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

The login and lock screens animate alike: content rises and fades in (340 ms), a wrong password shakes the field (380 ms) and success fades it out (160 ms) while the login blur clears into the desktop's first frame. A late wallpaper fades in over 250 ms. Typing works from the first frame. `animations = off` makes all of it immediate.

## Wallpaper

The login screen shows the last frame each account's desktop showed on that output, so nothing jumps at sign-in: the desktop starts on the same picture without a fade, and the lock screen falls back to it.

The desktop sends each finished frame to the `stilra-greeter-backdrop` service, which runs as the greeter user. It identifies the account by the connection's peer credentials, limits frames to 8192 pixels per edge and 8 outputs per account, replaces them atomically, and only the greeter can read them.

Without a published frame for a monitor, the greeter reads the account's wallpaper settings. The lock uses these settings when the desktop has no current picture. Connector settings override shared values. A matching monitor description takes precedence over both. Omitted settings inherit.

`path = @default` or `mode = solid` shows the color. `mode = @default` restores fill. `color = @default` restores `#1e1e2e`. If no color is set, the lock uses its theme and the greeter uses `#1e1e2e`. The greeter also shows this color for `wallpaper = off`.

The greeter accepts only regular files that the account owns inside its home (links leading out are refused), up to 16 megapixels. The lock screen runs as you and follows links.
