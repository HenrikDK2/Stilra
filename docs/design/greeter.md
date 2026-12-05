# Greeter

A mono clock and date sit above the centered sign-in controls on the blurred wallpaper. The circular avatar shows an AccountsService portrait or a neutral person glyph. The display name sits above an inset password field with a neutral border and a separate keyboard focus outline. Typing reveals the inline submit arrow. Caps Lock and authentication messages appear underneath. A failed sign-in marks the field with the theme's danger token.

Switch user sits at bottom center and opens an account list with avatars and names. Click an account, or type to filter by name, move with the arrow keys, and press Enter. Other user… accepts a manual username. The session tile in the lower left opens the session list. Escape closes either picker. Power tiles sit in the lower right and show their labels on keyboard focus. Sleep appears when logind answers `yes` to `CanSuspend`.

The greeter reads the selected account's `~/.config/stilra/config` and uses `STILRA_DEFAULT_CONFIG` when the account config is unreadable. A configured wallpaper must be readable by the greeter service account. A directory supplies its first decodable still image in path order. If no image can be read, the backdrop uses a gradient derived from the theme's background and muted text tokens.

Layout sizes follow output height in logical pixels, with an upper bound on very tall outputs. The Wayland buffer uses the output's integer scale. The backdrop is cached per output and rebuilt on wallpaper or size changes. Input and the minute deadline drive repaints.

## Headless reference

A scaled overview of the 1920 × 1080 headless frame and a center crop of the 5120 × 1440 headless frame. The other crops show the account picker and a failed attempt over the fallback gradient.

![Sign-in at 1920 × 1080](greeter-sign-in.png)

![Sign-in at 5120 × 1440](greeter-wide.png)

![Account picker with three users](greeter-accounts.png)

![Failed password with an inline message](greeter-error.png)
