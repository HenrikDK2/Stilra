# Greeter

## Sign-in

`stilra-greeter` shows a mono clock and date above a row of circular account portraits directly on blurred wallpaper. The active portrait and name are larger and brighter at the center above the inset password field. Click a portrait or name, or press Left or Right, to move that account to the center and clear and refocus the password field. Wayland frame callbacks pace the slide and resize. The greeter reads `animations { }` enabled and speed settings from `/etc/stilra/config`, with defaults from `STILRA_DEFAULT_CONFIG`. It switches instantly when animations are disabled. The selected local account supplies a readable wallpaper from its Stilra config, with a theme gradient fallback.

The row shows up to five accounts at a time. Longer lists use the bottom-center Switch user control as a fallback, with pointer selection, arrow keys and Enter, and type-to-filter by username or display name. `STILRA_GREETER_USERS` restricts the listed accounts. Other user… accepts a manual username for greetd and is available from the bottom center or the fallback list, including with an empty list. The lower-left picker lists installed Wayland sessions and defaults to Stilra. After a successful start, the greeter remembers the account and per-account session IDs in its private `$XDG_STATE_HOME/stilra/greeter` file, using the greeter's home state directory when unset. It restores the last account if currently listed and the session if still installed. Power controls sit in the lower right and show their labels on keyboard focus. Sleep appears when authorized. Power actions use logind. The login screen reads `theme { }` from `/etc/stilra/config`.

Focus starts in the password field. Tab and Shift+Tab traverse controls, Enter activates the focused control, and Escape clears the answer or cancels an empty authentication prompt. The greeter sends authentication and the selected session to greetd through `GREETD_SOCK`. It submits a pre-entered password to a conventional first password prompt and presents other secret and visible prompts, informational messages, and errors inline. Authentication errors return focus to the password field and use the danger token for the field border. After greetd accepts the session command, the greeter exits and greetd starts the authenticated session. The idle clock uses one deadline per minute.

Each portrait uses AccountsService or an outlined person glyph. The password field has separate neutral border and focus outline. Typing reveals the inline submit arrow. Caps Lock and authentication messages appear underneath.

The greeter reads the account config at `~/.config/stilra/config`, with `STILRA_DEFAULT_CONFIG` as fallback. Wallpaper must be readable by the greeter. A directory supplies its first decodable still image in path order.

Layout follows logical output height with an upper bound. Buffers use integer output scale. The backdrop cache is per output and rebuilds on image or size changes.

## Headless reference

A scaled overview of the 1920 × 1080 headless frame and a center crop of the 5120 × 1440 headless frame, both with three accounts. The other crops show the three-account row and a failed attempt over the fallback gradient.

![Sign-in at 1920 × 1080](greeter-sign-in.png)

![Sign-in at 5120 × 1440](greeter-wide.png)

![Account row with three users](greeter-accounts.png)

![Failed password with an inline message](greeter-error.png)
