//! `fv-files`: small file helpers the viewer's file operations build on.
//!
//! * [`hash_file`]: a BLAKE3 fingerprint of a file's bytes.
//! * [`copy_verified`]: copy into a hidden partial file, fsync, keep the file times, read the copy back and
//!   compare fingerprints, then rename into place, never replacing an existing file. A crash leaves either
//!   nothing, a `.<name>.fancyviewer-partial` file, or a complete verified copy.
//! * [`exiftool`]: one long-running ExifTool process (`-stay_open`).

pub mod exiftool;

use fv_platform::{CAN_SET_CREATED, Times, apply_times, read_times, rename_no_replace};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// File times may differ this much after a copy (FAT / exFAT keep 2-second steps).
const TIME_SLACK: Duration = Duration::from_secs(2);

/// BLAKE3 of a file's content, streamed (constant memory).
pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_hex().to_string())
}

/// Join a `/`-separated relative path safely: refuses `..`, roots and drive
/// prefixes so a crafted name can never escape the destination.
pub fn join_rel(root: &Path, rel: &str) -> io::Result<PathBuf> {
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        let c = Path::new(part).components().collect::<Vec<_>>();
        match c.as_slice() {
            [Component::Normal(n)] => p.push(n),
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("unsafe path component {part:?}"))),
        }
    }
    Ok(p)
}

fn partial_path(dst: &Path) -> PathBuf {
    let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dst.with_file_name(format!(".{name}.fancyviewer-partial"))
}

/// Result of [`copy_verified`].
#[derive(Debug)]
pub enum CopyResult {
    Copied { hash: String, warning: Option<String> },
    AlreadyPresent,
}

fn close_enough(a: SystemTime, b: SystemTime) -> bool {
    a.duration_since(b).or_else(|_| b.duration_since(a)).map(|d| d <= TIME_SLACK).unwrap_or(false)
}

fn hash_reader(mut r: impl Read, mut sink: Option<&mut File>) -> io::Result<(String, u64)> {
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n_total = 0u64;
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        if let Some(out) = sink.as_deref_mut() {
            out.write_all(&buf[..n])?;
        }
        n_total += n as u64;
    }
    Ok((h.finalize().to_hex().to_string(), n_total))
}

/// The verified copy. `dst` must not exist; it is never overwritten.
pub fn copy_verified(src: &Path, dst: &Path) -> io::Result<CopyResult> {
    let before = fs::metadata(src)?;
    let times: Times = read_times(src)?;
    if dst.exists() {
        // Planner avoided clashes; this is a race with something else writing.
        let same = hash_file(dst)? == hash_file(src)?;
        return if same {
            Ok(CopyResult::AlreadyPresent)
        } else {
            Err(io::Error::new(io::ErrorKind::AlreadyExists, "a different file appeared at the destination name"))
        };
    }
    let partial = partial_path(dst);
    if partial.exists() {
        fs::remove_file(&partial)?; // our own leftover (name is ours by construction)
    }
    let result = (|| -> io::Result<CopyResult> {
        let mut out = File::options().write(true).create_new(true).open(&partial)?;
        let (src_hash, n) = hash_reader(File::open(src)?, Some(&mut out))?;
        out.sync_all()?;
        apply_times(&out, &times)?;
        drop(out);

        let after = fs::metadata(src)?;
        if after.len() != before.len() || after.modified()? != before.modified()? || n != before.len() {
            return Err(io::Error::other("source changed while it was being copied"));
        }
        let (dst_hash, _) = hash_reader(File::open(&partial)?, None)?;
        if dst_hash != src_hash {
            return Err(io::Error::other("verification failed: copy differs from source"));
        }
        let t = read_times(&partial)?;
        let mut warning = None;
        if !close_enough(t.modified, times.modified) {
            return Err(io::Error::other("modified time could not be preserved"));
        }
        if t.modified != times.modified {
            warning = Some("destination filesystem rounds file times (e.g. FAT/exFAT)".to_string());
        }
        if CAN_SET_CREATED
            && let (Some(want), Some(got)) = (times.created, t.created)
            && !close_enough(want, got)
        {
            warning = Some("creation time could not be preserved on this filesystem".to_string());
        }
        rename_no_replace(&partial, dst)?;
        if let Some(parent) = dst.parent() {
            fv_platform::sync_dir(parent)?;
        }
        Ok(CopyResult::Copied { hash: src_hash, warning })
    })();
    if result.is_err() && partial.exists() {
        let _ = fs::remove_file(&partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_copy_never_overwrites() {
        let d = std::env::temp_dir().join(format!("fv_copy_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.jpg"), d.join("b.jpg"));
        fs::write(&a, b"picture bytes").unwrap();
        match copy_verified(&a, &b).unwrap() {
            CopyResult::Copied { hash, .. } => assert_eq!(hash, hash_file(&a).unwrap()),
            CopyResult::AlreadyPresent => panic!("b did not exist"),
        }
        assert_eq!(fs::read(&b).unwrap(), b"picture bytes");
        // The same file again: nothing written. A different file at the name: refused, left alone.
        assert!(matches!(copy_verified(&a, &b).unwrap(), CopyResult::AlreadyPresent));
        fs::write(&b, b"other").unwrap();
        assert!(copy_verified(&a, &b).is_err());
        assert_eq!(fs::read(&b).unwrap(), b"other");
        assert!(join_rel(&d, "../x").is_err());
        let _ = fs::remove_dir_all(&d);
    }
}
