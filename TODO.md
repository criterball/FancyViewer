# FancyViewer to-do list

Numbered so items can be referred to. Done items are removed (see the git history).

## Picture formats
Items 1–9 are done (AVIF, JPEG XL, plain TIFF, animated GIF / WebP, JPEG 2000, PSD, the small older formats, the film /
science / medical formats, SVG). The numbers stay as they were.

Items 10 (RAW decoding: our own develop stage), 10a (animated AVIF) and 10b (camera colours: learned from the
camera's own preview in each file) are done.
10c. Compressed Olympus ORF: craft-libs cannot read it yet, so the camera's preview is shown. Waiting for a
     decision on where the decoding method may come from (clean room).

## Video
Items 11–15a are done: MKV / WebM, AVI, MTS / M2TS / MPG / VOB; VP8, ProRes, DNxHD, MPEG-1/2, Motion JPEG and our
own MPEG-4 Part 2 (DivX / Xvid) decoder; playback through Apple's own engine for MP4 / MOV; sound in AVI and MPEG
(PCM, MP2, MP3, AC-3, and our own IMA / MS ADPCM decoder).

14a. MPEG-4 Part 2 leftovers: global motion compensation (DivX "GMC") is an approximation, direct mode in
     interlaced B pictures is not exact; data partitioning and shapes are refused. Needs a reference decoder to
     check against before changing.

## Photos library and devices
Items 16 (copies out of the Photos library named by the date taken) and 17 (USB sticks and cards under Places,
with Eject) are done.

## Done on macOS too
Items 18 (printing through the macOS Print dialog), 19 (desktop wallpaper), 20 (Undo of a move to the Trash) and
21 (old comments) are done.
