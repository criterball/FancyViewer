//! Thumbnail cache tools (Settings → Thumbnails): how big the cache is, empty it, keep it under a size limit
//! (the thumbnails not looked at for the longest time go first), and make thumbnails for a folder in advance so
//! browsing it later is instant. Thumbnails are only small copies; deleting them never touches a photo. Moved
//! from the Tauri app's `thumbcache.rs` (2026-11-28); the cache folder is now given by the caller.

use crate::{Res, err};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::SystemTime;

/// Is this a file the cache made? (`<2 hex>/<hex…>.jpg` or a leftover `.tmp…`.)
fn is_cache_file(dir: &Path, p: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(dir) else { return false };
    let parts: Vec<_> = rel.components().collect();
    if parts.len() != 2 {
        return false;
    }
    let sub = parts[0].as_os_str().to_string_lossy();
    let name = parts[1].as_os_str().to_string_lossy();
    sub.len() == 2
        && sub.bytes().all(|b| b.is_ascii_hexdigit())
        && name.len() > 16
        && name.bytes().take(16).all(|b| b.is_ascii_hexdigit())
        && (name.ends_with(".jpg") || name.contains(".tmp"))
}

/// Every cache file: (path, size, last used).
fn list(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for sub in rd.flatten() {
        if !sub.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(sub.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if !is_cache_file(dir, &p) {
                continue;
            }
            if let Ok(m) = f.metadata()
                && m.is_file()
            {
                out.push((p, m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)));
            }
        }
    }
    out
}

/// Remove the given files and any sub-folders left empty.
fn remove(dir: &Path, files: &[(PathBuf, u64, SystemTime)]) -> (usize, u64) {
    let (mut n, mut bytes) = (0, 0);
    for (p, len, _) in files {
        if std::fs::remove_file(p).is_ok() {
            n += 1;
            bytes += len;
        }
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for sub in rd.flatten() {
            let _ = std::fs::remove_dir(sub.path()); // only succeeds when empty
        }
    }
    (n, bytes)
}

/// The oldest-used files to remove so the rest fits in `max` bytes.
fn over_limit(mut files: Vec<(PathBuf, u64, SystemTime)>, max: u64) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max {
        return Vec::new();
    }
    files.sort_by_key(|f| f.2);
    let mut out = Vec::new();
    for f in files {
        if total <= max {
            break;
        }
        total -= f.1;
        out.push(f);
    }
    out
}

/// (thumbnails, bytes) in the cache.
pub fn info(dir: &Path) -> (usize, u64) {
    let l = list(dir);
    (l.len(), l.iter().map(|f| f.1).sum())
}

/// Empty the cache (thumbnails are made again when needed). Returns (files, bytes) removed.
pub fn clear(dir: &Path) -> (usize, u64) {
    remove(dir, &list(dir))
}

/// Keep the cache under `max_mb` megabytes (at least 50 MB).
pub fn trim(dir: &Path, max_mb: u64) -> (usize, u64) {
    remove(dir, &over_limit(list(dir), max_mb.max(50) * 1024 * 1024))
}

#[derive(Default, Debug, Clone)]
pub struct Prescan {
    pub photos: usize,
    pub made: usize,
    pub failed: usize,
    pub cancelled: bool,
}

/// Make the thumbnails of every photo and video in `root` now (sub-folders too if `recursive`), in the given
/// sizes (longest side in pixels). `progress(done, total, name)`.
pub fn prescan(
    cache_dir: &Path,
    root: &Path,
    recursive: bool,
    sizes: &[u32],
    progress: &(dyn Fn(usize, usize, &str) + Sync),
    cancel: &AtomicBool,
) -> Res<Prescan> {
    let sizes: Vec<u32> = sizes.iter().copied().filter(|s| (64..=4096).contains(s)).collect();
    if sizes.is_empty() {
        return Err("No thumbnail size chosen.".into());
    }
    let cache = fv_thumb::Cache::new(cache_dir);
    progress(0, 0, "Looking for photos…");
    let scan = fv_scan::scan(root).map_err(|e| format!("This folder cannot be read: {e}"))?;
    let files: Vec<fv_scan::FileEntry> = scan
        .files
        .into_iter()
        .filter(|f| matches!(f.kind, fv_model::MediaKind::Image | fv_model::MediaKind::Video))
        .filter(|f| recursive || !f.rel.contains('/'))
        .filter(|f| !f.rel.split('/').any(|part| part.starts_with('.')))
        .collect();
    let total = files.len();
    let (done, made, failed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    use rayon::prelude::*;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4))
        .build()
        .map_err(err)?;
    pool.install(|| {
        files.par_iter().for_each(|f| {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(meta) = std::fs::metadata(&f.abs) {
                let key = crate::thumb_key(&f.abs, &meta);
                let fmt = crate::real_format(&f.abs);
                let ok = sizes.iter().all(|&s| cache.get_sized(&key, &f.abs, fmt, s).is_ok());
                if ok { &made } else { &failed }.fetch_add(1, Ordering::SeqCst);
            } else {
                failed.fetch_add(1, Ordering::SeqCst);
            }
            let n = done.fetch_add(1, Ordering::SeqCst) + 1;
            if n.is_multiple_of(5) || n == total {
                progress(n, total, &f.name);
            }
        });
    });
    Ok(Prescan {
        photos: total,
        made: made.load(Ordering::SeqCst),
        failed: failed.load(Ordering::SeqCst),
        cancelled: cancel.load(Ordering::SeqCst),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn only_cache_files_are_touched() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        std::fs::create_dir_all(dir.join("ab")).unwrap();
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        std::fs::write(dir.join("ab/abcdef0123456789abcdef0123456789.jpg"), b"x").unwrap();
        std::fs::write(dir.join("ab/abcdef0123456789abcdef0123456789_640.jpg"), b"xy").unwrap();
        std::fs::write(dir.join("ab/notes.txt"), b"keep").unwrap();
        std::fs::write(dir.join("photos/IMG_0001.jpg"), b"keep").unwrap();
        std::fs::write(dir.join("readme.jpg"), b"keep").unwrap();
        assert_eq!(info(dir), (2, 3));
        assert_eq!(clear(dir), (2, 3));
        assert!(dir.join("ab/notes.txt").exists());
        assert!(dir.join("photos/IMG_0001.jpg").exists());
        assert!(dir.join("readme.jpg").exists());
    }

    #[test]
    fn trim_removes_the_least_recently_used_first() {
        let t = |s| UNIX_EPOCH + Duration::from_secs(s);
        let f = |n: &str, len, s| (PathBuf::from(n), len, t(s));
        let files = vec![f("new", 40, 300), f("old", 40, 100), f("mid", 40, 200)];
        let gone: Vec<_> = over_limit(files.clone(), 80).into_iter().map(|x| x.0).collect();
        assert_eq!(gone, [PathBuf::from("old")]);
        let gone: Vec<_> = over_limit(files.clone(), 40).into_iter().map(|x| x.0).collect();
        assert_eq!(gone, [PathBuf::from("old"), PathBuf::from("mid")]);
        assert!(over_limit(files, 120).is_empty());
    }

    #[test]
    fn prescan_makes_thumbnails() {
        let d = tempfile::tempdir().unwrap();
        let photos = d.path().join("p");
        std::fs::create_dir_all(&photos).unwrap();
        image::RgbImage::from_pixel(40, 30, image::Rgb([10, 200, 30])).save(photos.join("a.jpg")).unwrap();
        let cache = d.path().join("cache");
        let r = prescan(&cache, &photos, true, &[320], &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((r.photos, r.made, r.failed), (1, 1, 0));
        assert_eq!(info(&cache).0, 1);
    }
}
