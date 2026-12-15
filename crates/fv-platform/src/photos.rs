//! The Photos library, through Photos' own interface (PhotoKit) — never by touching its files.
//!
//! - [`delete`] asks Photos to delete pictures. macOS shows its own question ("Allow FancyViewer to delete
//!   …?") and the pictures go to Photos' *Recently Deleted* album, where they can be recovered for 30 days;
//!   iCloud and the library's database stay in step.
//! - [`present`] lists which pictures the library still has (not deleted), so the browser can leave out
//!   deleted ones whose files Photos keeps until it empties Recently Deleted. It never asks for access.
//!
//! A picture's file inside the library is `originals/<X>/<UUID>.<ext>` (a Live Photo's video
//! `<UUID>_3.mov`); Photos knows it as `<UUID>/L0/001`.

use std::collections::HashSet;
use std::path::Path;

/// The picture's identity in Photos, from its file name inside the library.
pub fn uuid_of(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?;
    let id = name.split(['.', '_']).next()?;
    (id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then(|| id.to_ascii_uppercase())
}

/// Ask Photos to delete these pictures (identities from [`uuid_of`]). Blocks until the user has answered
/// macOS's question, so call it off the main thread. Returns how many Photos deleted.
pub fn delete(uuids: &[String]) -> Result<usize, String> {
    #[cfg(target_os = "macos")]
    return mac::delete(uuids);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = uuids;
        Err("Only on macOS.".into())
    }
}

/// The identities of the pictures Photos still has (hidden ones included, deleted ones not), when FancyViewer
/// already may read the library; `None` otherwise (nothing is asked).
pub fn present() -> Option<HashSet<String>> {
    #[cfg(target_os = "macos")]
    return mac::present();
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2_06::rc::Retained;
    use objc2_06::runtime::ProtocolObject;
    use objc2_foundation_03::{NSArray, NSString};
    use objc2_photos::{
        PHAccessLevel, PHAsset, PHAssetChangeRequest, PHAuthorizationStatus, PHFetchOptions, PHFetchResult,
        PHPhotoLibrary,
    };
    use std::collections::HashSet;
    use std::sync::mpsc::channel;

    fn status() -> PHAuthorizationStatus {
        // SAFETY: a plain class method.
        unsafe { PHPhotoLibrary::authorizationStatusForAccessLevel(PHAccessLevel::ReadWrite) }
    }

    fn allowed(s: PHAuthorizationStatus) -> bool {
        s == PHAuthorizationStatus::Authorized || s == PHAuthorizationStatus::Limited
    }

    /// Access, asking the user the first time.
    fn ask() -> PHAuthorizationStatus {
        let s = status();
        if s != PHAuthorizationStatus::NotDetermined {
            return s;
        }
        let (tx, rx) = channel();
        let handler = RcBlock::new(move |s: PHAuthorizationStatus| {
            let _ = tx.send(s);
        });
        // SAFETY: the handler is a valid block; it may be called on any thread (it only sends).
        unsafe { PHPhotoLibrary::requestAuthorizationForAccessLevel_handler(PHAccessLevel::ReadWrite, &handler) };
        rx.recv().unwrap_or(PHAuthorizationStatus::Denied)
    }

    fn fetch_options() -> Retained<PHFetchOptions> {
        // SAFETY: plain object creation and a property setter.
        unsafe {
            let o = PHFetchOptions::new();
            o.setIncludeHiddenAssets(true);
            o
        }
    }

    pub fn delete(uuids: &[String]) -> Result<usize, String> {
        if !allowed(ask()) {
            return Err("FancyViewer may not change your Photos library. To allow it: System Settings → Privacy & \
                        Security → Photos → FancyViewer."
                .into());
        }
        let ids: Vec<Retained<NSString>> = uuids.iter().map(|u| NSString::from_str(&format!("{u}/L0/001"))).collect();
        let ids = NSArray::from_retained_slice(&ids);
        let opts = fetch_options();
        // SAFETY: valid arguments; the result is an immutable fetch result.
        let assets: Retained<PHFetchResult<PHAsset>> =
            unsafe { PHAsset::fetchAssetsWithLocalIdentifiers_options(&ids, Some(&opts)) };
        // SAFETY: count of a valid fetch result.
        let n = unsafe { assets.count() };
        if n == 0 {
            return Err("Photos does not know these pictures (already deleted?).".into());
        }
        let to_delete = assets.clone();
        let change = RcBlock::new(move || {
            // SAFETY: called by Photos inside its change block, where change requests belong.
            unsafe { PHAssetChangeRequest::deleteAssets(ProtocolObject::from_ref(&*to_delete)) };
        });
        // SAFETY: the block lives until the call returns; performChangesAndWait runs it synchronously.
        let lib = unsafe { PHPhotoLibrary::sharedPhotoLibrary() };
        let block_ptr = RcBlock::as_ptr(&change);
        match unsafe { lib.performChangesAndWait_error(block_ptr) } {
            Ok(()) => Ok(n),
            Err(e) if e.code() == 3072 => Err("Nothing was deleted (you chose not to).".into()),
            Err(e) => Err(format!("Photos could not delete them: {}", e.localizedDescription())),
        }
    }

    pub fn present() -> Option<HashSet<String>> {
        if !allowed(status()) {
            return None;
        }
        let opts = fetch_options();
        // SAFETY: a plain fetch; reading identifiers of the returned assets.
        unsafe {
            let all = PHAsset::fetchAssetsWithOptions(Some(&opts));
            let n = all.count();
            let mut set = HashSet::with_capacity(n);
            for i in 0..n {
                let id = all.objectAtIndex(i).localIdentifier().to_string();
                if let Some(u) = id.split('/').next() {
                    set.insert(u.to_ascii_uppercase());
                }
            }
            Some(set)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_from_the_file_name() {
        let u = "0A1B2C3D-0000-4000-8000-00000000ABCD";
        assert_eq!(uuid_of(Path::new(&format!("/L/originals/0/{u}.heic"))).as_deref(), Some(u));
        assert_eq!(uuid_of(Path::new(&format!("/L/originals/0/{}_3.mov", u.to_lowercase()))).as_deref(), Some(u));
        assert_eq!(uuid_of(Path::new("/x/IMG_0001.jpg")), None);
    }
}
