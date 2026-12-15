//! Files the system asks FancyViewer to open: a double-click in Finder on a picture whose default app is
//! FancyViewer, "Open With", or files dropped on its Dock icon. On macOS these come as an Apple event, not
//! as command-line arguments; an application delegate takes them and queues them here for the app to show.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
type Waker = Box<dyn Fn() + Send + Sync>;
static WAKE: OnceLock<Waker> = OnceLock::new();

/// The files asked for since the last call.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Called when a file arrives (the app asks for a repaint, so it is shown at once).
pub fn set_waker(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(f));
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn arrived(paths: Vec<PathBuf>) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
    if let Some(w) = WAKE.get() {
        w();
    }
}

/// Start listening. Call on the main thread after the window system's event loop is created and before
/// it runs, so files of the launch itself are caught too.
pub fn install() {
    #[cfg(target_os = "macos")]
    mac::install();
}

#[cfg(target_os = "macos")]
mod mac {
    //! winit keeps its own application delegate (and needs it to stay its own), so instead of replacing it
    //! the one method macOS calls with the files to open, `application:openURLs:`, is added to its class.
    use objc2::ffi;
    use objc2::runtime::{AnyObject, Sel};
    use objc2::sel;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{MainThreadMarker, NSArray, NSURL};
    use std::path::PathBuf;

    /// `-(void)application:(NSApplication *)app openURLs:(NSArray<NSURL *> *)urls`
    unsafe extern "C" fn open_urls(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, urls: *mut NSArray<NSURL>) {
        // A panic must not cross into Objective-C.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // SAFETY: AppKit passes a valid NSArray of NSURL (or nil).
            let Some(urls) = (unsafe { urls.as_ref() }) else { return };
            let paths: Vec<PathBuf> = urls
                .iter()
                // SAFETY: `path` only reads the URL.
                .filter_map(|u| unsafe { u.path() })
                .map(|p| PathBuf::from(p.to_string()))
                .collect();
            super::arrived(paths);
        }));
    }

    pub fn install() {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        // SAFETY: reading the delegate on the main thread.
        let Some(delegate) = (unsafe { app.delegate() }) else { return };
        // SAFETY: every protocol object is an Objective-C object.
        let obj: &AnyObject = unsafe { &*(objc2::rc::Retained::as_ptr(&delegate).cast::<AnyObject>()) };
        let class = obj.class();
        let imp: unsafe extern "C" fn(*mut AnyObject, Sel, *mut AnyObject, *mut NSArray<NSURL>) = open_urls;
        // SAFETY: the class is a real, registered class; the function matches the type encoding
        // "v@:@@" (void return; self, _cmd, two objects); class_addMethod leaves an existing method alone.
        unsafe {
            ffi::class_addMethod(
                class as *const _ as *mut ffi::objc_class,
                sel!(application:openURLs:).as_ptr(),
                Some(std::mem::transmute::<
                    unsafe extern "C" fn(*mut AnyObject, Sel, *mut AnyObject, *mut NSArray<NSURL>),
                    unsafe extern "C" fn(),
                >(imp)),
                c"v@:@@".as_ptr(),
            );
        }
    }
}
