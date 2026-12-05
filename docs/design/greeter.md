# Greeter

A mono clock and date sit above the sign-in controls on the blurred wallpaper. The selected account has a large circular avatar and a full-opacity name at the center. Smaller, dimmed avatars and names flank it when more accounts are available. Each avatar shows an AccountsService portrait or an outlined person glyph. The inset password field sits below the selected account with a neutral border and a separate keyboard focus outline. Typing reveals the inline submit arrow. Caps Lock and authentication messages appear underneath. A failed sign-in marks the field with the theme's danger token.

Click an avatar or press Left or Right to move its account to the center. The row slides and the avatars resize while the password field clears and regains focus. With more than five accounts, the row shows up to five at a time and the bottom-center Switch user control opens a searchable list. Other user… accepts a manual username from the bottom center or from that list. The session tile in the lower left opens the session list. Escape closes either picker. Power tiles sit in the lower right and show their labels on keyboard focus. Sleep appears when logind answers `yes` to `CanSuspend`.

The greeter reads the selected account's `~/.config/stilra/config` and uses `STILRA_DEFAULT_CONFIG` when the account config is unreadable. A configured wallpaper must be readable by the greeter service account. A directory supplies its first decodable still image in path order. If no image can be read, the backdrop uses a gradient derived from the theme's background and muted text tokens.

Layout sizes follow output height in logical pixels, with an upper bound on very tall outputs. The Wayland buffer uses the output's integer scale. The backdrop is cached per output and rebuilt on wallpaper or size changes. Wayland frame callbacks pace account transitions. The row switches instantly when animations are disabled.

## Headless reference

A scaled overview of the 1920 × 1080 headless frame and a center crop of the 5120 × 1440 headless frame, both with three accounts. The other crops show the three-account row and a failed attempt over the fallback gradient.

![Sign-in at 1920 × 1080](greeter-sign-in.png)

![Sign-in at 5120 × 1440](greeter-wide.png)

![Account row with three users](greeter-accounts.png)

![Failed password with an inline message](greeter-error.png)
