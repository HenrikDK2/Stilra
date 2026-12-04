# Desktop cost ranking

loaded machine, indicative

Source [2026-12-04-6ed332bc-1920x1080-desktop.json](2026-12-04-6ed332bc-1920x1080-desktop.json). Three independent runs per row. Costs are medians of run percentiles. Spread is maximum minus minimum run p99, in the cost unit.

Frame-budget and stall overrides lead. Within each group, sort by p50 × frequency. Stall threshold 50 ms. Switches and PSS have separate units and follow timed costs. Configurations are alternatives. Latency spans overlap.

| Operation · output · effects | Cost p50 | p95 | p99 | Frequency/h | Weighted impact | Override flag | Owner module | p99 spread |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: |
| Client commit/frame · 5120x1440 · on | 14.7892 ms | 22.8727 | 32.7297 | 108000 | 1597.22982 s/h | 120 Hz miss | compositor/render | 34.8519 |
| Client commit/frame · 5120x1440 · off | 10.9430 ms | 16.8166 | 17.4162 | 108000 | 1181.84184 s/h | 120 Hz miss | compositor/render | 14.8694 |
| Float drag · 5120x1440 · on | 6.0044 ms | 10.3363 | 12.0819 | 720 | 4.32316 s/h | 120 Hz miss | compositor/drag | 11.8690 |
| Float resize · 5120x1440 · on | 9.8695 ms | 12.6347 | 14.2195 | 360 | 3.55303 s/h | 120 Hz miss | compositor/drag | 27.8208 |
| Workspace switch · 5120x1440 · on | 7.1369 ms | 9.6631 | 10.9904 | 60 | 0.42821 s/h | 120 Hz miss | compositor/commands | 3.9655 |
| Window map · 5120x1440 · on | 23.6484 ms | 30.3303 | 38.3840 | 12 | 0.28378 s/h | 120 Hz miss | compositor/state/commit | 10.5395 |
| Window map · 1920x1080 · on | 16.0100 ms | 16.6804 | 18.1678 | 12 | 0.19212 s/h | 120 Hz miss | compositor/state/commit | 29.8466 |
| Layout change · 5120x1440 · on | 26.7410 ms | 38.0626 | 39.4118 | 6 | 0.16045 s/h | 120 Hz miss | wm-core/layout | 2.2780 |
| Layout change · 1920x1080 · on | 19.8825 ms | 30.6285 | 31.3817 | 6 | 0.11930 s/h | 120 Hz miss | wm-core/layout | 6.4125 |
| Window unmap · 5120x1440 · on | 5.7440 ms | 11.4894 | 17.1433 | 12 | 0.06893 s/h | 120 Hz miss | compositor/state/lifecycle | 3.6836 |
| Window map · 5120x1440 · off | 5.1577 ms | 8.9213 | 9.6108 | 12 | 0.06189 s/h | 120 Hz miss | compositor/state/commit | 1.9166 |
| CPU under 120 Hz client · 5120x1440 · on | 602.7365 ms CPU/s | 681.5875 | 681.5875 | 900 | 542.46281 s/h | continuous | compositor/render | 76.5724 |
| CPU under 120 Hz client · 5120x1440 · off | 600.9586 ms CPU/s | 681.0958 | 681.0958 | 900 | 540.86276 s/h | continuous | compositor/render | 34.1693 |
| Client commit/frame · 1920x1080 · on | 1.6295 ms | 2.2361 | 2.6019 | 108000 | 175.98719 s/h | — | compositor/render | 11.7722 |
| Client commit/frame · 1920x1080 · off | 1.5711 ms | 2.9433 | 3.1511 | 108000 | 169.68420 s/h | — | compositor/render | 1.2668 |
| CPU under 120 Hz client · 1920x1080 · on | 181.0706 ms CPU/s | 247.0309 | 247.0309 | 900 | 162.96358 s/h | continuous | compositor/render | 185.4887 |
| CPU under 120 Hz client · 1920x1080 · off | 67.9006 ms CPU/s | 71.8511 | 71.8511 | 900 | 61.11051 s/h | continuous | compositor/render | 22.6219 |
| Pointer motion · 5120x1440 · on | 0.0424 ms | 0.0605 | 0.0734 | 90000 | 3.81699 s/h | — | compositor/pointer | 0.0173 |
| Pointer motion · 1920x1080 · off | 0.0341 ms | 0.0415 | 0.0479 | 90000 | 3.06549 s/h | — | compositor/pointer | 0.0538 |
| Pointer motion · 1920x1080 · on | 0.0340 ms | 0.0473 | 0.0593 | 90000 | 3.06189 s/h | — | compositor/pointer | 0.0060 |
| Pointer motion · 5120x1440 · off | 0.0300 ms | 0.0494 | 0.0574 | 90000 | 2.69730 s/h | — | compositor/pointer | 0.0201 |
| Wallpaper transition frame · 5120x1440 · on | 2.2650 ms | 4.2560 | 5.1930 | 480 | 1.08720 s/h | — | wallpaper + compositor/render | 3.5980 |
| Wallpaper transition frame · 5120x1440 · off | 2.1700 ms | 4.1690 | 4.7770 | 480 | 1.04160 s/h | — | wallpaper + compositor/render | 1.8520 |
| Float drag · 5120x1440 · off | 0.8800 ms | 1.8687 | 2.3110 | 720 | 0.63363 s/h | — | compositor/drag | 0.2941 |
| Float drag · 1920x1080 · on | 0.8617 ms | 1.1472 | 1.3133 | 720 | 0.62045 s/h | — | compositor/drag | 0.2019 |
| Wallpaper transition frame · 1920x1080 · off | 0.7630 ms | 1.7880 | 2.1470 | 480 | 0.36624 s/h | — | wallpaper + compositor/render | 1.8530 |
| Float resize · 5120x1440 · off | 0.9420 ms | 1.7238 | 2.0771 | 360 | 0.33911 s/h | — | compositor/drag | 1.3097 |
| Float resize · 1920x1080 · on | 0.8910 ms | 1.4550 | 1.5554 | 360 | 0.32077 s/h | — | compositor/drag | 1.3364 |
| Key press · 5120x1440 · on | 0.0515 ms | 0.0616 | 0.0640 | 6000 | 0.30883 s/h | — | compositor/input | 1.3977 |
| Wallpaper transition frame · 1920x1080 · on | 0.4990 ms | 0.7800 | 1.2210 | 480 | 0.23952 s/h | — | wallpaper + compositor/render | 0.2080 |
| Float drag · 1920x1080 · off | 0.1893 ms | 0.2520 | 0.3454 | 720 | 0.13633 s/h | — | compositor/drag | 0.1024 |
| Key press · 5120x1440 · off | 0.0195 ms | 0.0287 | 0.0362 | 6000 | 0.11695 s/h | — | compositor/input | 0.0111 |
| Workspace switch · 5120x1440 · off | 1.9437 ms | 2.7893 | 3.0107 | 60 | 0.11662 s/h | — | compositor/commands | 0.5804 |
| Key press · 1920x1080 · off | 0.0154 ms | 0.0221 | 0.0282 | 6000 | 0.09253 s/h | — | compositor/input | 0.0037 |
| Key press · 1920x1080 · on | 0.0152 ms | 0.0228 | 0.0311 | 6000 | 0.09103 s/h | — | compositor/input | 0.0074 |
| Float resize · 1920x1080 · off | 0.1842 ms | 0.2220 | 0.2809 | 360 | 0.06632 s/h | — | compositor/drag | 0.0361 |
| Workspace switch · 1920x1080 · on | 0.9213 ms | 1.5213 | 1.5483 | 60 | 0.05528 s/h | — | compositor/commands | 1.9102 |
| Window unmap · 5120x1440 · off | 3.9309 ms | 5.7466 | 6.8750 | 12 | 0.04717 s/h | — | compositor/state/lifecycle | 2.0222 |
| Layout change · 5120x1440 · off | 3.5607 ms | 5.2410 | 7.9268 | 6 | 0.02136 s/h | — | wm-core/layout | 3.5447 |
| Window map · 1920x1080 · off | 1.2712 ms | 2.4893 | 3.6211 | 12 | 0.01525 s/h | — | compositor/state/commit | 1.5324 |
| Window unmap · 1920x1080 · on | 1.1062 ms | 1.5087 | 1.8812 | 12 | 0.01327 s/h | — | compositor/state/lifecycle | 4.0516 |
| Window unmap · 1920x1080 · off | 1.0380 ms | 1.9479 | 2.2841 | 12 | 0.01246 s/h | — | compositor/state/lifecycle | 0.2544 |
| Workspace switch · 1920x1080 · off | 0.1734 ms | 0.2063 | 0.2529 | 60 | 0.01041 s/h | — | compositor/commands | 0.0196 |
| Focus change · 5120x1440 · on | 0.0424 ms | 0.0538 | 0.0618 | 180 | 0.00763 s/h | — | compositor/input | 0.0151 |
| Focus change · 5120x1440 · off | 0.0409 ms | 0.0504 | 0.0730 | 180 | 0.00736 s/h | — | compositor/input | 0.0639 |
| Focus change · 1920x1080 · on | 0.0288 ms | 0.0380 | 0.0753 | 180 | 0.00519 s/h | — | compositor/input | 0.0681 |
| Layout change · 1920x1080 · off | 0.6664 ms | 1.2359 | 1.5830 | 6 | 0.00400 s/h | — | wm-core/layout | 0.3336 |
| Focus change · 1920x1080 · off | 0.0200 ms | 0.0293 | 0.0381 | 180 | 0.00361 s/h | — | compositor/input | 0.0954 |
| Autostart · 5120x1440 · off | 5.7299 ms | 8.9038 | 10.3791 | 0.5 | 0.00286 s/h | — | compositor/autostart | 0.7273 |
| Autostart · 5120x1440 · on | 5.7084 ms | 13.2943 | 15.8604 | 0.5 | 0.00285 s/h | — | compositor/autostart | 2.9507 |
| Startup · 5120x1440 · off | 9.1770 ms | 11.2597 | 12.8767 | 0.125 | 0.00115 s/h | — | compositor/main | 3.6982 |
| Startup · 5120x1440 · on | 9.1216 ms | 13.9161 | 15.7664 | 0.125 | 0.00114 s/h | — | compositor/main | 2.4077 |
| Autostart · 1920x1080 · on | 2.0235 ms | 2.6495 | 2.7797 | 0.5 | 0.00101 s/h | — | compositor/autostart | 0.2907 |
| Config reload · 5120x1440 · on | 3.9762 ms | 11.8283 | 16.8165 | 0.25 | 0.00099 s/h | — | compositor/config | 8.8802 |
| Autostart · 1920x1080 · off | 1.9092 ms | 3.3188 | 4.0506 | 0.5 | 0.00095 s/h | — | compositor/autostart | 2.5748 |
| Startup · 1920x1080 · off | 6.4112 ms | 7.3742 | 7.8347 | 0.125 | 0.00080 s/h | — | compositor/main | 1.4262 |
| Startup · 1920x1080 · on | 5.8980 ms | 6.7148 | 7.2483 | 0.125 | 0.00074 s/h | — | compositor/main | 0.7237 |
| Config reload · 5120x1440 · off | 1.1756 ms | 2.7782 | 3.4516 | 0.25 | 0.00029 s/h | — | compositor/config | 2.0263 |
| Config reload · 1920x1080 · on | 0.8972 ms | 1.0403 | 1.1696 | 0.25 | 0.00022 s/h | — | compositor/config | 0.1121 |
| Config reload · 1920x1080 · off | 0.2334 ms | 0.3848 | 0.4360 | 0.25 | 0.00006 s/h | — | compositor/config | 0.3190 |
| Idle wakeups · 1920x1080 · off | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 |
| Idle wakeups · 1920x1080 · on | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 |
| Idle wakeups · 5120x1440 · off | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 |
| Idle wakeups · 5120x1440 · on | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 |
| PSS · 5120x1440 · on | 116.5850 MiB | 116.5869 | 116.5869 | 3600 | 116.58496 MiB·h/h | continuous | compositor | 0.0117 |
| PSS · 5120x1440 · off | 86.2910 MiB | 86.2920 | 86.2920 | 3600 | 86.29102 MiB·h/h | continuous | compositor | 0.0010 |
| PSS · 1920x1080 · on | 34.3818 MiB | 34.3828 | 34.3828 | 3600 | 34.38184 MiB·h/h | continuous | compositor | 0.0029 |
| PSS · 1920x1080 · off | 25.7588 MiB | 25.7598 | 25.7598 | 3600 | 25.75879 MiB·h/h | continuous | compositor | 0.0039 |
