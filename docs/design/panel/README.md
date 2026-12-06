# Panel

The square, 72-logical-pixel rail runs flush with the left edge and reserves its width. Workspaces and apps sit at the top. Tray icons, system indicators, the Quick Settings chevron and the clock sit at the bottom.

- [Rail and tray](rail.md)
- [Quick Settings and calendar](dashboard.md)
- [Theme tokens](../../../libs/toolkit/ui/src/default-theme.conf)

## Panel behavior

Quick Settings and popovers attach to the rail. Opening the drawer leaves the reserved width fixed. The rail requests background blur when the compositor supports it. Controls update as services appear or leave.

See [panel configuration and behavior](../../behavior.md#panel).
