# Desktop cost ranking

loaded machine, indicative

Source [2026-12-04-6ed332bc-1920x1080-desktop.json](2026-12-04-6ed332bc-1920x1080-desktop.json). Three independent runs per row. Costs are medians of run percentiles. Spread is maximum minus minimum run p99, in the cost unit. Cold max is the worst of the first five qualifying frames across the three fixed-effects runs.

Frame-budget and stall overrides lead. Within each group, sort by p50 × frequency. Stall threshold 50 ms. Switches and PSS have separate units and follow timed costs. Configurations are alternatives. Latency spans overlap.

The stock drag keeps its loaded-baseline override (p99 16.723 ms, cde3900) when fresh runs meet the budget. The row's costs come from the fresh runs.

| Operation · output · effects | Cost p50 | p95 | p99 | Frequency/h | Weighted impact | Override flag | Owner module | p99 spread | Cold max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | ---: |
| Client commit/frame · 5120x1440 · off | 31.5533 ms | 44.7461 | 48.5621 | 108000 | 3407.75780 s/h | 120 Hz miss | compositor/render | 11.0360 | — |
| Client commit/frame · 5120x1440 · on | 27.1832 ms | 34.3612 | 36.6910 | 108000 | 2935.78225 s/h | 120 Hz miss | compositor/render | 5.7451 | — |
| Client commit/frame · 1920x1080 · on | 12.7322 ms | 21.9250 | 25.1651 | 108000 | 1375.08278 s/h | 120 Hz miss | compositor/render | 7.0737 | — |
| Client commit/frame · 1920x1080 · off | 3.9002 ms | 6.9979 | 10.2190 | 108000 | 421.22290 s/h | 120 Hz miss | compositor/render | 4.5350 | — |
| Float drag · 5120x1440 · off | 13.4994 ms | 19.8566 | 21.2645 | 720 | 9.71953 s/h | 120 Hz miss | compositor/drag | 2.0117 | — |
| Float drag · 5120x1440 · on | 5.4023 ms | 8.3667 | 10.2534 | 720 | 3.88965 s/h | 120 Hz miss | compositor/drag | 10.4614 | — |
| Wallpaper transition frame · 5120x1440 · off | 7.6830 ms | 14.9830 | 16.7550 | 480 | 3.68784 s/h | 120 Hz miss | wallpaper + compositor/render | 7.4300 | — |
| Float resize · 5120x1440 · on | 8.1491 ms | 15.9697 | 21.8275 | 360 | 2.93368 s/h | 120 Hz miss | compositor/drag | 25.8567 | — |
| Wallpaper transition frame · 5120x1440 · on | 5.0770 ms | 7.6830 | 9.6670 | 480 | 2.43696 s/h | 120 Hz miss | wallpaper + compositor/render | 4.9130 | — |
| Float drag over tile · 5120x1440 · on | 2.9146 ms | 8.0731 | 12.8680 | 720 | 2.09852 s/h | 120 Hz miss | compositor/drag | 5.8024 | — |
| Output-sized stock drag · 5120x1440 · off | 2.6558 ms | 4.0513 | 4.9740 | 720 | 1.91216 s/h | 120 Hz miss (loaded baseline) | compositor/drag | 4.5042 | — |
| Workspace switch · 5120x1440 · off | 15.3397 ms | 22.1848 | 24.3721 | 60 | 0.92038 s/h | 120 Hz miss | compositor/commands | 1.4419 | — |
| Workspace switch · 5120x1440 · on | 7.9140 ms | 12.3217 | 14.5509 | 60 | 0.47484 s/h | 120 Hz miss | compositor/commands | 2.3568 | — |
| Window map · 5120x1440 · off | 26.9296 ms | 34.7645 | 37.5607 | 12 | 0.32315 s/h | 120 Hz miss | compositor/state/commit | 24.1012 | — |
| Window map · 5120x1440 · on | 22.0424 ms | 30.2718 | 32.6276 | 12 | 0.26451 s/h | 120 Hz miss | compositor/state/commit | 27.1705 | — |
| Layout change · 5120x1440 · off | 33.1140 ms | 49.5753 | 64.3039 | 6 | 0.19868 s/h | 120 Hz miss, stall | wm-core/layout | 46.0145 | — |
| Window unmap · 5120x1440 · off | 16.0220 ms | 22.1272 | 24.0980 | 12 | 0.19226 s/h | 120 Hz miss | compositor/state/lifecycle | 12.8779 | — |
| Window unmap · 5120x1440 · on | 10.0668 ms | 15.5401 | 19.2234 | 12 | 0.12080 s/h | 120 Hz miss | compositor/state/lifecycle | 6.1628 | — |
| Layout change · 5120x1440 · on | 19.3282 ms | 25.7711 | 26.8063 | 6 | 0.11597 s/h | 120 Hz miss | wm-core/layout | 8.0187 | — |
| Window map · 1920x1080 · on | 6.0742 ms | 9.3450 | 11.6498 | 12 | 0.07289 s/h | 120 Hz miss | compositor/state/commit | 1.5352 | — |
| Layout change · 1920x1080 · on | 9.2009 ms | 14.8196 | 17.1435 | 6 | 0.05521 s/h | 120 Hz miss | wm-core/layout | 0.5451 | — |
| Layout change · 1920x1080 · off | 4.0682 ms | 8.9224 | 11.1231 | 6 | 0.02441 s/h | 120 Hz miss | wm-core/layout | 3.1963 | — |
| CPU under 120 Hz client · 1920x1080 · on | 559.1937 ms CPU/s | 578.7114 | 578.7114 | 900 | 503.27431 s/h | continuous | compositor/render | 10.4128 | — |
| CPU under 120 Hz client · 5120x1440 · off | 533.7345 ms CPU/s | 553.6402 | 553.6402 | 900 | 480.36101 s/h | continuous | compositor/render | 76.3309 | — |
| CPU under 120 Hz client · 1920x1080 · off | 385.5938 ms CPU/s | 406.5252 | 406.5252 | 900 | 347.03445 s/h | continuous | compositor/render | 95.4183 | — |
| CPU under 120 Hz client · 5120x1440 · on | 336.6787 ms CPU/s | 472.5649 | 472.5649 | 900 | 303.01081 s/h | continuous | compositor/render | 193.5313 | — |
| Effects redraw · 5120x1440 · 75%/24/20% | 2.2597 ms | 2.8552 | 3.1886 | 108000 | 244.05106 s/h | — | compositor/render | 2.8789 | 9.3858 |
| Effects redraw · 1920x1080 · 75%/24/20% | 0.4766 ms | 0.8359 | 1.1559 | 108000 | 51.47723 s/h | — | compositor/render | 0.4651 | 1.6712 |
| Pointer motion · 5120x1440 · off | 0.0984 ms | 0.3757 | 0.4498 | 90000 | 8.85258 s/h | — | compositor/pointer | 0.8526 | — |
| Pointer motion · 1920x1080 · on | 0.0554 ms | 0.1942 | 0.2621 | 90000 | 4.98699 s/h | — | compositor/pointer | 0.3844 | — |
| Pointer motion · 1920x1080 · off | 0.0453 ms | 0.0801 | 0.3785 | 90000 | 4.08069 s/h | — | compositor/pointer | 1.5764 | — |
| Pointer motion · 5120x1440 · on | 0.0343 ms | 0.0549 | 0.0655 | 90000 | 3.09069 s/h | — | compositor/pointer | 0.0185 | — |
| Effects wallpaper fade · 5120x1440 · 75%/24/20% | 4.2415 ms | 6.0744 | 7.0096 | 480 | 2.03592 s/h | — | wallpaper + compositor/render | 5.2644 | 11.8825 |
| Wallpaper transition frame · 1920x1080 · on | 2.8210 ms | 4.5660 | 5.3600 | 480 | 1.35408 s/h | — | wallpaper + compositor/render | 1.0630 | — |
| Float drag over tile · 5120x1440 · off | 1.7100 ms | 2.8151 | 3.2690 | 720 | 1.23123 s/h | — | compositor/drag | 3.3337 | — |
| Float drag over tile · 1920x1080 · on | 1.1252 ms | 2.6129 | 4.1426 | 720 | 0.81018 s/h | — | compositor/drag | 3.3844 | — |
| Float resize at visible edge · 5120x1440 · on | 2.0846 ms | 3.8110 | 4.9068 | 360 | 0.75045 s/h | — | compositor/drag | 19.0552 | — |
| Float drag · 1920x1080 · off | 0.8145 ms | 1.3748 | 1.6874 | 720 | 0.58645 s/h | — | compositor/drag | 0.3915 | — |
| Wallpaper transition frame · 1920x1080 · off | 0.9210 ms | 1.2810 | 1.8430 | 480 | 0.44208 s/h | — | wallpaper + compositor/render | 1.5940 | — |
| Float drag · 1920x1080 · on | 0.5476 ms | 2.5620 | 4.3883 | 720 | 0.39430 s/h | — | compositor/drag | 1.0135 | — |
| Key press · 1920x1080 · off | 0.0504 ms | 0.5535 | 1.6868 | 6000 | 0.30253 s/h | — | compositor/input | 0.6502 | — |
| Key press · 5120x1440 · off | 0.0503 ms | 0.1690 | 0.3692 | 6000 | 0.30157 s/h | — | compositor/input | 0.3897 | — |
| Effects wallpaper fade · 1920x1080 · 75%/24/20% | 0.6122 ms | 0.9489 | 1.3596 | 480 | 0.29384 s/h | — | wallpaper + compositor/render | 0.0311 | 2.5368 |
| Float resize at visible edge · 1920x1080 · on | 0.7872 ms | 2.9143 | 4.5743 | 360 | 0.28339 s/h | — | compositor/drag | 2.6434 | — |
| Key press · 1920x1080 · on | 0.0379 ms | 0.1432 | 0.5057 | 6000 | 0.22741 s/h | — | compositor/input | 0.2527 | — |
| Float resize · 1920x1080 · on | 0.5343 ms | 1.4084 | 2.0539 | 360 | 0.19235 s/h | — | compositor/drag | 1.4262 | — |
| Key press · 5120x1440 · on | 0.0266 ms | 0.0829 | 0.1774 | 6000 | 0.15979 s/h | — | compositor/input | 0.2456 | — |
| Float drag over tile · 1920x1080 · off | 0.1707 ms | 0.3642 | 0.4415 | 720 | 0.12291 s/h | — | compositor/drag | 0.1974 | — |
| Float resize at visible edge · 5120x1440 · off | 0.1480 ms | 0.4910 | 0.8001 | 360 | 0.05327 s/h | — | compositor/drag | 3.4911 | — |
| Workspace switch · 1920x1080 · off | 0.7902 ms | 1.3642 | 1.7502 | 60 | 0.04741 s/h | — | compositor/commands | 1.4427 | — |
| Window map · 1920x1080 · off | 3.5052 ms | 6.4311 | 8.3255 | 12 | 0.04206 s/h | — | compositor/state/commit | 2.7339 | — |
| Window unmap · 1920x1080 · on | 2.7194 ms | 5.2064 | 7.3742 | 12 | 0.03263 s/h | — | compositor/state/lifecycle | 2.1217 | — |
| Window unmap · 1920x1080 · off | 2.1343 ms | 3.7005 | 4.5632 | 12 | 0.02561 s/h | — | compositor/state/lifecycle | 0.4210 | — |
| Workspace switch · 1920x1080 · on | 0.4180 ms | 2.0195 | 2.6641 | 60 | 0.02508 s/h | — | compositor/commands | 0.9042 | — |
| Float resize · 5120x1440 · off | 0.0342 ms | 0.1094 | 0.1315 | 360 | 0.01232 s/h | — | compositor/drag | 0.6334 | — |
| Focus change · 1920x1080 · on | 0.0556 ms | 0.1532 | 0.2563 | 180 | 0.01001 s/h | — | compositor/input | 0.1629 | — |
| Focus change · 5120x1440 · on | 0.0478 ms | 0.1330 | 0.1822 | 180 | 0.00860 s/h | — | compositor/input | 0.4162 | — |
| Focus change · 5120x1440 · off | 0.0430 ms | 0.0513 | 0.0995 | 180 | 0.00774 s/h | — | compositor/input | 0.0925 | — |
| Autostart · 5120x1440 · on | 15.0661 ms | 22.7467 | 24.1797 | 0.5 | 0.00753 s/h | — | compositor/autostart | 4.2076 | — |
| Autostart · 5120x1440 · off | 13.6734 ms | 20.2931 | 24.9679 | 0.5 | 0.00684 s/h | — | compositor/autostart | 16.4530 | — |
| Float resize · 1920x1080 · off | 0.0155 ms | 0.0278 | 0.0317 | 360 | 0.00559 s/h | — | compositor/drag | 0.0228 | — |
| Float resize at visible edge · 1920x1080 · off | 0.0144 ms | 0.0324 | 0.0376 | 360 | 0.00519 s/h | — | compositor/drag | 0.0644 | — |
| Focus change · 1920x1080 · off | 0.0187 ms | 0.0304 | 0.0420 | 180 | 0.00337 s/h | — | compositor/input | 0.0127 | — |
| Config reload · 5120x1440 · off | 12.6669 ms | 18.1655 | 21.0582 | 0.25 | 0.00317 s/h | — | compositor/config | 2.1313 | — |
| Autostart · 1920x1080 · on | 5.6768 ms | 11.9125 | 13.6744 | 0.5 | 0.00284 s/h | — | compositor/autostart | 0.5993 | — |
| Autostart · 1920x1080 · off | 5.4633 ms | 9.8517 | 12.4073 | 0.5 | 0.00273 s/h | — | compositor/autostart | 4.7027 | — |
| Startup · 1920x1080 · on | 19.1332 ms | 40.1111 | 43.6379 | 0.125 | 0.00239 s/h | — | compositor/main | 239.1133 | — |
| Startup · 5120x1440 · off | 18.4610 ms | 23.1172 | 25.7997 | 0.125 | 0.00231 s/h | — | compositor/main | 1.0150 | — |
| Config reload · 5120x1440 · on | 7.7616 ms | 10.5720 | 11.6425 | 0.25 | 0.00194 s/h | — | compositor/config | 2.5739 | — |
| Startup · 5120x1440 · on | 14.4555 ms | 20.1525 | 24.0199 | 0.125 | 0.00181 s/h | — | compositor/main | 5.7134 | — |
| Startup · 1920x1080 · off | 8.0586 ms | 9.3615 | 9.8579 | 0.125 | 0.00101 s/h | — | compositor/main | 1.7688 | — |
| Config reload · 1920x1080 · off | 0.6863 ms | 1.0559 | 1.9151 | 0.25 | 0.00017 s/h | — | compositor/config | 5.5423 | — |
| Config reload · 1920x1080 · on | 0.4063 ms | 1.0332 | 1.8031 | 0.25 | 0.00010 s/h | — | compositor/config | 2.7641 | — |
| Idle wakeups · 1920x1080 · off | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — |
| Idle wakeups · 1920x1080 · on | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — |
| Idle wakeups · 5120x1440 · off | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — |
| Idle wakeups · 5120x1440 · on | 0.0000 switch/s | 0.0000 | 0.0000 | 900 | 0.00000 switch/h | continuous | compositor/main | 0.0000 | — |
| PSS · 5120x1440 · on | 86.7930 MiB | 86.7930 | 86.7930 | 3600 | 86.79297 MiB·h/h | continuous | compositor | 0.0000 | — |
| PSS · 5120x1440 · off | 86.5166 MiB | 86.5176 | 86.5176 | 3600 | 86.51660 MiB·h/h | continuous | compositor | 0.0000 | — |
| PSS · 1920x1080 · on | 26.0088 MiB | 26.0098 | 26.0098 | 3600 | 26.00879 MiB·h/h | continuous | compositor | 0.0010 | — |
| PSS · 1920x1080 · off | 25.9824 MiB | 25.9824 | 25.9824 | 3600 | 25.98242 MiB·h/h | continuous | compositor | 0.0010 | — |
