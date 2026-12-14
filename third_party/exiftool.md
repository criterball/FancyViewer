# ExifTool 13.68

- **What:** Phil Harvey's ExifTool, the Perl version (`Image-ExifTool-13.68.tar.gz`). macOS includes Perl, so
  nothing else is needed.
- **Source:** https://exiftool.org (the download is hosted on SourceForge). `scripts/fetch_exiftool.sh` checks it
  against the SHA-256 that exiftool.org publishes in `checksums.txt`
  (`5924f8d1c12f1ac2327eaa0fc59516506d3ae14fdaf5e691b025a0946c2453ef`).
- **Licence:** the same as Perl (Artistic License or GPL). It runs as a separate process, so it can be bundled
  with a GPL-3.0 program. It is placed in `FancyViewer.app/Contents/Resources/exiftool/`.
- **Used for:** writing only — star ratings, picture information (date, title, keywords, place) and removing
  information. Reading (the information panel) is FancyViewer's own code (`fv-meta/src/info`), checked against
  ExifTool by `crates/fv-app/tests/own_reader_vs_exiftool.rs`. One `-stay_open` process, one command per file, 60 seconds at most per file.
- **Safety:** a verified safety copy of the file is made first, and Cmd+Z restores it. `-P` keeps the file
  dates. On macOS ExifTool keeps them only to the whole second, so FancyViewer puts the exact times back
  afterwards (`fv-files/src/exiftool.rs`).
- **Upgrading:** read the ExifTool change log for security fixes, then update `VERSION` and `SHA256` in
  `scripts/fetch_exiftool.sh`.
