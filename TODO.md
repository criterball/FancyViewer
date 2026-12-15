# FancyViewer to-do list

Numbered so items can be referred to. Done items are removed (see the git history).

## Picture formats
Items 1–9 are done (AVIF, JPEG XL, plain TIFF, animated GIF / WebP, JPEG 2000, PSD, the small older formats, the film /
science / medical formats, SVG). The numbers stay as they were.

10. Real RAW decoding (the sensor data, not the embedded preview). craft-libs has the RAW file reader but not yet the
    develop stage (demosaic, white balance, camera colours): that part would be our own. DNG files carry their own
    colour data; other makes need per-camera colour data.
10a. Animated AVIF: today only its first picture shows.

## Video
Items 11–13 are done (MKV / WebM, AVI, MTS / M2TS / MPG / VOB), and in 14 VP8, ProRes, DNxHD, MPEG-1/2 and Motion JPEG.

14. MPEG-4 Part 2 (DivX / Xvid): craft-libs has no decoder for it yet.
15. Smooth playback on the Mac with Apple's own video engine (AVFoundation / VideoToolbox, graphics chip).
15a. Sound in AVI and MPEG files: PCM, MP2 and AC-3 are switched on but not yet tried on a real file.

## Photos library and devices
16. Copies taken out of the Photos library: name them by the date taken instead of Photos' code names.
17. USB sticks and memory cards under Places while they are plugged in.

## Not available on macOS yet
20. Undo of a move to the Trash (today: Put Back in Finder).

## Housekeeping
21. Old code comments that still mention "the Tauri app": reword.

## Much later
18. Printing directly (Save as PDF works).
19. Setting the desktop wallpaper.
