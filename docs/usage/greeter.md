# Greeter

Enable greetd through [NixOS](nix.md#nixos) for user and session selection.
Failed sign-in retains its error and allows retry in the same greeter.
Failed cancellation requires a fresh connection.

- greetd always restarts, so a crashed greeter returns to the login screen.
- `services.stilra.greeter.users` takes login names (letters, digits, `_`, `.`, `-`);
  anything else fails evaluation.
- Accounts with the same display name also show their login name.
- The compositor and greeter disable core dumps and process inspection.

## Wallpaper

Before sign-in the greeter reads an account's wallpaper with its own privileges. It accepts
only regular files owned by that account inside its home (links leading out are refused)
and sources up to 16 megapixels. The lock screen runs as you and follows links.
