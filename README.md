# FancyViewer

> ⚠️ **Experimental software — use at your own risk.** Keep a backup of pictures that matter. There is no
> warranty of any kind (see the GPL licence).

A fast picture viewer and browser for macOS, written in Rust. Browse folders as thumbnails, look at pictures
full screen, make quick edits, and tidy up, all without importing anything into a library.

- **File browser:** a folder tree, thumbnails in three sizes, list and details views, favourites, filters by
  stars, tags or name.
- **Full-screen viewer:** panels appear at the screen edges (edit, information, the folder's pictures, zoom).
  ← → previous / next picture, ⌘← ⌘→ first / last, ↑ ↓ previous / next folder.
- **Editing:** rotate, flip, crop (JPEG lossless), resize, straighten, canvas, colour and light, retouch,
  frame and watermark. Edits stay in memory until you save; a new copy is made by default.
- **Organising:** star ratings written into the picture (the standard place other programs read), tags,
  compare 2 to 4 pictures side by side, batch convert / resize / rename, contact sheets, PDF and ZIP,
  slideshow with music.
- **Safe:** files are never overwritten, copies are verified, file dates are kept, and almost everything can
  be undone with ⌘Z.
- **Photos library:** Apple Photos' library is shown as one list by date taken. FancyViewer never changes its
  files; deleting goes through Photos (macOS asks, and the pictures go to *Recently Deleted*).
- **Open with FancyViewer:** Settings has a tick box per kind of file to make FancyViewer the app Finder opens
  it with (and to give it back). Files opened from Finder, Open With or the Dock icon show in the viewer.
- **Portable and private:** settings and thumbnails live in `FancyViewerData` next to the app. Nothing is
  sent anywhere; FancyViewer does not use the internet.

**Pictures:** JPEG, PNG, GIF (animated), BMP, WebP (animated), TIFF, HEIC / HEIF, AVIF, JPEG XL, JPEG 2000,
JPEG-LS, Photoshop PSD / PSB, SVG, camera RAW (the camera's preview), TGA, ICO, QOI, PBM / PGM / PPM, PCX, DDS,
IFF, XPM, Sun Raster, SGI, OpenEXR, Radiance HDR, DPX, Cineon, FITS, DICOM.
**Video:** MP4, MOV, MKV, WebM, AVI, MTS / M2TS / TS, MPG / VOB with H.264, HEVC, VP8, VP9, AV1, MPEG-1/2,
Motion JPEG, ProRes or DNxHD pictures. All decoding is pure Rust; no FFmpeg is needed.

Picture information (EXIF, GPS, XMP, IPTC) is read by FancyViewer's own code, written from the public
standards and tested against ExifTool. ExifTool is bundled only for writing.

## Install

Download the `.dmg` from [Releases](../../releases), open it and drag FancyViewer to Applications. It runs on
macOS 11 or later, Apple Silicon and Intel. It is not signed by a registered Apple developer, so the first time
macOS refuses to open it: click **Done**, then **System Settings → Privacy & Security → Open Anyway** (once).

## Build

Needs Rust (rustup, edition 2024) and the Xcode command line tools.

```sh
scripts/fetch_exiftool.sh          # once: ExifTool, checked against its published SHA-256
cargo run -p fancyviewer -- ~/Pictures
scripts/make_mac_app.sh dist       # dist/FancyViewer.app: Apple Silicon + Intel, ad-hoc signed
scripts/make_dmg.sh dist           # the app and dist/FancyViewer-<version>.dmg for installing
scripts/check.sh                   # format, lint and tests
```

Test files for the formats: `cargo run -p fv-image --example samples -- <folder>` (pictures) and
`cargo run -p fv-video --example clips -- <folder>` (videos).

## Layout

| Folder | What |
|---|---|
| `apps/fancyviewer` | the app: browser, viewer, editor, dialogs |
| `crates/fv-app` | file operations with undo, batch jobs, stars, picture information, printing to PDF |
| `crates/fv-image`, `fv-video`, `fv-thumb` | decoding, video frames, the thumbnail cache |
| `crates/fv-adjust` | colour and light, effects, retouch |
| `crates/fv-meta`, `fv-scan` | our own EXIF / GPS / XMP / IPTC reader (`fv-meta/src/info`), video metadata; recognising file formats |
| `crates/fv-files`, `fv-platform`, `fv-model` | verified copy, ExifTool process, system calls, shared types |

## Licence

**GPL-3.0-or-later.** Anyone sharing FancyViewer or a changed version must keep it open. Third-party code
and its licences: [third_party/README.md](third_party/README.md) and
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

FancyViewer is built with the help of Claude (Anthropic's AI assistant).
