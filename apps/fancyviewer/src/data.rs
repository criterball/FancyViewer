//! Where FancyViewer keeps its own files: ALWAYS `FancyViewerData` beside the program (on macOS beside
//! `FancyViewer.app`, never inside it: writing into the app would break its signature).
//!
//! The app is portable: settings and the thumbnail cache live in that folder, nothing in the system's own
//! folders (no ~/Library, no AppData). If that folder cannot be written (a locked stick, /Applications
//! without write access), the app says so instead of quietly falling back to the computer's own folders.

use std::path::PathBuf;

pub const DATA_DIR: &str = "FancyViewerData";

pub struct DataDirs {
    pub root: PathBuf,
    pub cache: PathBuf,
}

/// The data folder, created and proven writable; `Err` is a message for the user.
pub fn data_dirs() -> Result<DataDirs, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find where FancyViewer is running from: {e}"))?;
    let dir = program_folder(&exe).ok_or("Cannot find the FancyViewer folder.")?;
    let root = dir.join(DATA_DIR);
    let cache = root.join("cache");
    let not_writable = |e: std::io::Error| {
        format!(
            "FancyViewer keeps all its files in its own folder, but it cannot write to\n{}\n({e}).\n\n\
             Copy FancyViewer to a folder you can write to (for example a USB stick or a folder in your \
             home folder) and start it from there.",
            root.display()
        )
    };
    std::fs::create_dir_all(&cache).map_err(not_writable)?;
    let probe = root.join(format!(".write_test_{}", std::process::id()));
    std::fs::write(&probe, b"ok").map_err(not_writable)?;
    let _ = std::fs::remove_file(&probe);
    Ok(DataDirs { root, cache })
}

/// The folder the program lives in: for `X/FancyViewer.app/Contents/MacOS/FancyViewer` that is `X`.
fn program_folder(exe: &std::path::Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    if dir.ends_with("Contents/MacOS") {
        let bundle = dir.parent()?.parent()?;
        if bundle.extension().is_some_and(|e| e == "app") {
            return bundle.parent().map(|p| p.to_path_buf());
        }
    }
    Some(dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn data_goes_beside_the_app_bundle() {
        let f = |p: &str| program_folder(Path::new(p)).unwrap();
        assert_eq!(f("/x/y/FancyViewer.app/Contents/MacOS/FancyViewer"), Path::new("/x/y"));
        assert_eq!(f("/x/y/FancyViewer"), Path::new("/x/y"));
    }
}
