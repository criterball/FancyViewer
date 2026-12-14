//! ExifTool comes with FancyViewer (no network, nothing installed): on macOS inside the app at
//! `FancyViewer.app/Contents/Resources/exiftool/exiftool` (the Perl version; macOS has Perl), on Windows
//! `exiftool\exiftool.exe` in the program folder.

use crate::{Res, err};
use std::path::{Path, PathBuf};

pub fn path() -> Res<PathBuf> {
    let name = if cfg!(windows) { "exiftool.exe" } else { "exiftool" };
    let exe = std::env::current_exe().map_err(err)?;
    let dir = exe.parent().ok_or("no program folder")?;
    for p in [dir.join("../Resources/exiftool").join(name), dir.join("exiftool").join(name)] {
        if p.is_file() {
            return Ok(p);
        }
    }
    // Development builds and tests (target\debug, target\…\deps): the project's own copy.
    if cfg!(debug_assertions) {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/exiftool").join(name);
        if dev.is_file() {
            return Ok(dev);
        }
    }
    Err("ExifTool is missing from FancyViewer, so stars and picture information cannot be written. Please copy FancyViewer again.".into())
}

/// Run ExifTool once with these arguments (a short-lived process; `-stay_open` lives in cs-geo).
pub fn run(args: &[String]) -> Res<Vec<String>> {
    let mut et = fv_files::exiftool::ExifTool::start(&path()?).map_err(err)?;
    et.run(args).map_err(err)
}
