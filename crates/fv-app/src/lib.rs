//! `fv-app`: FancyViewer's application logic without any user interface: the edit session, photo information
//! (ExifTool), lossless crop and removing information, wallpaper, file housekeeping with Undo. The native UI
//! (`apps/fancyviewer`) calls it from worker threads. Moved here from the Tauri app's `src-tauri`
//! (2026-11-27); the logic is the same, only the Tauri glue is gone.

pub mod batch;
pub mod create;
pub mod edit;
pub mod exiftool;
pub mod fileops;
pub mod meta;
pub mod print;
pub mod privacy;
pub mod rating;
pub mod thumbcache;
pub mod wallpaper;

use std::path::Path;

pub type Res<T> = Result<T, String>;

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn now_unix() -> i64 {
    fv_model::civil::system_to_unix(std::time::SystemTime::now())
}

/// Progress of a job over many files.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
}

/// The real format from the first bytes (a renamed file is still recognised).
pub fn real_format(p: &Path) -> fv_scan::Format {
    use std::io::Read;
    let mut head = [0u8; 512];
    let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    fv_scan::sniff(&head[..n], &ext)
}

/// Open any picture, RAW files through their embedded preview when the codecs cannot read them.
pub fn open_any(p: &Path) -> Res<fv_image::Photo> {
    match fv_image::open(p) {
        Ok(ph) => Ok(ph),
        Err(e) => {
            if real_format(p).kind() == fv_model::MediaKind::Image
                && let Some(jpg) = fv_meta::raw_preview(p)
            {
                return fv_image::open_bytes(&jpg).map_err(|_| e);
            }
            Err(e)
        }
    }
}

/// Key of a file's thumbnail in the shared cache (`FancyViewerData\cache`): path, size and modified time, so a
/// changed file gets a new thumbnail. The File browser, Duplicates and People all use it.
pub fn thumb_key(p: &Path, m: &std::fs::Metadata) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"fthumb1\0");
    h.update(p.as_os_str().as_encoded_bytes());
    h.update(&m.len().to_le_bytes());
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    h.update(&t.to_le_bytes());
    // The change time too: saving an edit keeps the photo's modified date (and a lossless turn can keep
    // its size), but every rewrite of the file moves this one, so a changed photo never shows its old
    // thumbnail.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        h.update(&m.ctime().to_le_bytes());
        h.update(&m.ctime_nsec().to_le_bytes());
    }
    h.finalize().to_hex()[..32].to_string()
}
