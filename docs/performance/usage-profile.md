# Desktop usage profile

Estimated mixed desktop hour, averaged over an eight-hour day. Count events unless basis is seconds. Never sum overlapping spans as CPU time.

| Operation | Frequency/h | Basis | Owner module |
| --- | ---: | --- | --- |
| Client commit/frame | 108000 | 15 min full-output updates at 120 Hz | compositor/render |
| Effects redraw | 108000 | Same update rate, translucent blurred windows over wallpaper | compositor/render |
| Effects wallpaper fade | 480 | Same wallpaper transition rate, blur rebuilds | wallpaper + compositor/render |
| Pointer motion | 90000 | 12 min motion at 125 reports/s | compositor/pointer |
| Key press | 6000 | 20 min typing, five keys/s | compositor/input |
| Focus change | 180 | Three switches/min | compositor/input |
| Workspace switch | 60 | One switch/min | compositor/commands |
| Window map | 12 | Twelve windows opened | compositor/state/commit |
| Window unmap | 12 | Twelve windows closed | compositor/state/lifecycle |
| Layout change | 6 | One change per ten minutes | wm-core/layout |
| Float drag | 720 | Twelve half-second drags at 120 motions/s | compositor/drag |
| Output-sized stock drag | 720 | Same drag rate, output-sized client/stock config | compositor/drag |
| Float drag over tile | 720 | Same drag rate, tiled client underneath | compositor/drag |
| Float resize | 360 | Six half-second resizes at 120 motions/s | compositor/drag |
| Float resize at visible edge | 360 | Same resize rate, edge inside output | compositor/drag |
| Config reload | 0.25 | Two saves per workday | compositor/config |
| Wallpaper transition frame | 480 | Four one-second transitions at 120 Hz | wallpaper + compositor/render |
| Autostart | 0.5 | Four app launches per login | compositor/autostart |
| Startup | 0.125 | One login per workday | compositor/main |
| Idle wakeups | 900 | 15 idle min in seconds | compositor/main |
| PSS | 3600 | Resident all hour | compositor |
| CPU under 120 Hz client | 900 | 15 animated min in seconds | compositor/render |
