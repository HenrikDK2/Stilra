# Benchmark weights

Runtime input to [cost ranking](../../tools/bench/src/report/ranking.rs): estimated hourly averages over eight hours, not measured telemetry. Rates count events unless the basis is seconds; overlapping spans ≠ summed CPU.

| Operation | Frequency/h | Basis | Owner module |
| --- | ---: | --- | --- |
| Client commit/frame | 108000 | 15 min full-output updates at 120 Hz | compositor/render |
| Effects redraw | 108000 | Same rate; blurred translucent windows over wallpaper | compositor/render |
| Effects wallpaper fade | 480 | Wallpaper transitions; blur rebuilds | wallpaper + compositor/render |
| Pointer motion | 90000 | 12 min motion at 125 reports/s | compositor/pointer |
| Key press | 6000 | 20 min typing, five keys/s | compositor/input |
| Focus change | 180 | 3 switches/min | compositor/input |
| Workspace switch | 60 | 1 switch/min | compositor/commands |
| Window map | 12 | 12 windows opened | compositor/state/commit |
| Window unmap | 12 | 12 windows closed | compositor/state/lifecycle |
| Layout change | 6 | 1 change/10 min | wm-core/layout |
| Float drag | 720 | 12 half-second drags at 120 motions/s | compositor/drag |
| Output-sized stock drag | 720 | Same rate; output-sized client/stock config | compositor/drag |
| Float drag over tile | 720 | Same rate; tiled client beneath | compositor/drag |
| Float resize | 360 | 6 half-second resizes at 120 motions/s | compositor/drag |
| Float resize at visible edge | 360 | Same rate; edge inside output | compositor/drag |
| Config reload | 0.25 | 2 saves/workday | compositor/config |
| Wallpaper transition frame | 480 | 4 × 1 s at 120 Hz | wallpaper + compositor/render |
| Autostart | 0.5 | 4 app launches/login | compositor/autostart |
| Startup | 0.125 | 1 login/workday | compositor/main |
| Idle wakeups | 900 | 15 idle min, seconds | compositor/main |
| PSS | 3600 | Resident all hour | compositor |
| CPU under 120 Hz client | 900 | 15 animated min, seconds | compositor/render |
