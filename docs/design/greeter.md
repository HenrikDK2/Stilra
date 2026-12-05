# Greeter

The clock and date sit above a centered sign-in card. The card contains an accent avatar, the display name, an account chevron when multiple users are available, and one credential field with an inline submit arrow. Caps Lock appears inside the field. Authentication messages sit below it. A failed sign-in marks the field with the theme's danger token.

The session chip opens a list. Arrow keys move the selection, Enter confirms it, and Escape closes the list. The opposite corner holds the power controls. Keyboard focus reveals each control's name. Suspend appears when logind answers `yes` to `CanSuspend`.

The greeter reads the selected account's `~/.config/stilra/config` and uses `STILRA_DEFAULT_CONFIG` when the account config is unreadable. A configured wallpaper must be readable by the greeter service account. A directory supplies its first decodable still image in path order. If no image can be read, the backdrop uses a gradient derived from the theme's glass and accent tokens.

The layout and hit targets use output-local logical pixels. The Wayland buffer uses the output's integer buffer scale. The backdrop is cached per output and rebuilt on a wallpaper or size change. Input and the minute deadline drive repaints.

## Headless reference

The overview and card crop come from 1920 × 1080 headless frames. The overview uses the flow wallpaper. The card crop shows a failed attempt over the fallback gradient.

![Sign-in card over a blurred wallpaper](greeter-sign-in.png)

![Failed password with an inline message](greeter-error.png)
