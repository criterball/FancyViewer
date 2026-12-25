# Third-party code and data in FancyViewer

FancyViewer is GPL-3.0-or-later. Everything below is compatible with that licence.

| Part | Used for | Licence | Notes |
|---|---|---|---|
| [egui / eframe](https://github.com/emilk/egui) (storytold fork, pinned commit) | the user interface | MIT or Apache-2.0 | |
| [winit](https://github.com/rust-windowing/winit) (storytold fork, pinned commit) | windows and input | Apache-2.0 | |
| [craft-libs](https://github.com/storytold/craft-libs) 77c7c62 | image and video decoding, colour and develop maths; the MPEG-4 Part 2 code tables in `crates/fv-video/src/mpeg4/tables.rs` are copied from its MPEG-4 encoder (the decoder itself is ours) | MIT or Apache-2.0 | review: [photocraft-craft-libs.md](photocraft-craft-libs.md); its NOTICE is passed on in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) |
| [resvg / usvg](https://github.com/linebender/resvg) 0.48, [tiny-skia](https://github.com/linebender/tiny-skia), [fontdb](https://github.com/RazrFalcon/fontdb) (through craft-svg) | drawing SVG files | Apache-2.0 or MIT; tiny-skia BSD-3-Clause | |
| [objc2](https://github.com/madsmtm/objc2), objc2-app-kit, objc2-foundation, objc2-photos, block2, dispatch2 | macOS: files opened from Finder, deleting through Photos, playing videos with AVFoundation (objc2-av-foundation, objc2-core-media, objc2-core-video, objc2-core-foundation) | MIT, Apache-2.0 or Zlib | |
| [ExifTool](https://exiftool.org) 13.68, bundled | writing stars and picture information | Artistic or GPL | [exiftool.md](exiftool.md) |
| [Inter](https://rsms.me/inter/) 4 | the UI font (as "FancyViewer UI") | SIL OFL 1.1 | `apps/fancyviewer/fonts/src/Inter-OFL.txt` |
| [Tabler Icons](https://tabler.io/icons) 3.50.0 | icons in the UI font | MIT | `apps/fancyviewer/fonts/src/Tabler-LICENSE.txt` |
| [image](https://github.com/image-rs/image), [blake3](https://github.com/BLAKE3-team/BLAKE3), [trash](https://github.com/Byron/trash-rs), [cpal](https://github.com/RustAudio/cpal), [rfd](https://github.com/PolyMeilex/rfd), serde and the other crates in `Cargo.lock` | decoding, hashing, Trash, sound, file dialogs | MIT, Apache-2.0, BSD, Zlib, CC0, Unicode-3.0 | |

Picture information is read by our own code (`crates/fv-meta/src/info`), not by a library.

Check before a release: `cargo audit` and the licences of new crates (`cargo tree`).
