# Greeter

## Sign-in

A mono clock and date sit above circular portraits on blurred wallpaper. The active portrait and name sit above an inset password field. Left and Right cycle accounts. The bottom controls select the Wayland session, switch users and open power actions.

Focus starts in the password field. Typing reveals the submit arrow. Caps Lock, authentication messages and errors appear beneath the field. An authentication error adds a danger-colored outline and returns focus to the field.

The greeter restores the last available account and its session. It uses the selected account's readable wallpaper and a theme gradient as fallback. See [greeter startup](../behavior.md#greeter).

![Headless sign-in with one account and the gradient backdrop](greeter-sign-in.png)

![Rejected password with the danger outline and inline error](greeter-error.png)
