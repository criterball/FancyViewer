# Third-party code and data in FancyViewer

FancyViewer is GPL-3.0-or-later. Everything below is compatible with that licence.

| Part | Used for | Licence | Notes |
|---|---|---|---|
| [egui / eframe](https://github.com/emilk/egui) (storytold fork, pinned commit) | the user interface | MIT or Apache-2.0 | |
| [winit](https://github.com/rust-windowing/winit) (storytold fork, pinned commit) | windows and input | Apache-2.0 | |
| [craft-libs](https://github.com/storytold/craft-libs) 77c7c62 | image and video decoding, colour and develop maths | MIT or Apache-2.0 | review: [photocraft-craft-libs.md](photocraft-craft-libs.md); its NOTICE is passed on in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) |
| [kamadak-exif](https://github.com/kamadak/exif-rs) 0.6 | reading EXIF | BSD-2-Clause | review: [kamadak-exif.md](kamadak-exif.md) |
| [ExifTool](https://exiftool.org) 13.68, bundled | writing stars and picture information | Artistic or GPL | [exiftool.md](exiftool.md) |
| [Inter](https://rsms.me/inter/) 4 | the UI font (as "FancyViewer UI") | SIL OFL 1.1 | `apps/fancyviewer/fonts/src/Inter-OFL.txt` |
| [Tabler Icons](https://tabler.io/icons) 3.50.0 | icons in the UI font | MIT | `apps/fancyviewer/fonts/src/Tabler-LICENSE.txt` |
| [image](https://github.com/image-rs/image), [blake3](https://github.com/BLAKE3-team/BLAKE3), [trash](https://github.com/Byron/trash-rs), [cpal](https://github.com/RustAudio/cpal), [rfd](https://github.com/PolyMeilex/rfd), serde and the other crates in `Cargo.lock` | decoding, hashing, Trash, sound, file dialogs | MIT, Apache-2.0, BSD, Zlib, CC0 | |

Check before a release: `cargo audit` and the licences of new crates (`cargo tree`).
