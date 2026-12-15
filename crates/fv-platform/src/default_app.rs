//! Which app opens a kind of file when it is double-clicked (macOS Launch Services), and changing it.
//! Kinds are Uniform Type Identifiers such as `public.jpeg`; apps are bundle identifiers.

/// The app that opens `uti` now (its bundle identifier, lower case), if any.
pub fn get(uti: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    return mac::get(uti);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = uti;
        None
    }
}

/// Make `bundle_id` open `uti` (for viewing and editing).
pub fn set(uti: &str, bundle_id: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return mac::set(uti, bundle_id);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (uti, bundle_id);
        Err("Only on macOS.".into())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void};

    type CFStringRef = *const c_void;
    const UTF8: u32 = 0x0800_0100;
    const ROLES_ALL: u32 = 0xFFFF_FFFF;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(a: *const c_void, b: *const u8, n: isize, enc: u32, ext: u8) -> CFStringRef;
        fn CFStringGetCString(s: CFStringRef, buf: *mut c_char, size: isize, enc: u32) -> u8;
        fn CFRelease(p: *const c_void);
    }
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSCopyDefaultRoleHandlerForContentType(uti: CFStringRef, role: u32) -> CFStringRef;
        fn LSSetDefaultRoleHandlerForContentType(uti: CFStringRef, role: u32, bundle: CFStringRef) -> i32;
    }

    /// An owned CFString, released when dropped.
    struct Cf(CFStringRef);
    impl Cf {
        fn new(s: &str) -> Option<Cf> {
            // SAFETY: the bytes are valid UTF-8 of the given length; a null result is checked.
            let r = unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) };
            (!r.is_null()).then_some(Cf(r))
        }
        fn text(&self) -> Option<String> {
            let mut buf = [0 as c_char; 512];
            // SAFETY: `self.0` is a valid CFString and `buf` is as large as the size passed.
            let ok = unsafe { CFStringGetCString(self.0, buf.as_mut_ptr(), buf.len() as isize, UTF8) };
            if ok == 0 {
                return None;
            }
            // SAFETY: CFStringGetCString wrote a NUL-terminated string into `buf`.
            let c = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
            Some(c.to_string_lossy().into_owned())
        }
    }
    impl Drop for Cf {
        fn drop(&mut self) {
            // SAFETY: we own one reference (a Create / Copy result).
            unsafe { CFRelease(self.0) }
        }
    }

    pub fn get(uti: &str) -> Option<String> {
        let u = Cf::new(uti)?;
        // SAFETY: `u` is a valid CFString; the result follows the Copy rule (we release it).
        let r = unsafe { LSCopyDefaultRoleHandlerForContentType(u.0, ROLES_ALL) };
        if r.is_null() {
            return None;
        }
        Cf(r).text().map(|s| s.to_ascii_lowercase())
    }

    pub fn set(uti: &str, bundle_id: &str) -> Result<(), String> {
        let (Some(u), Some(b)) = (Cf::new(uti), Cf::new(bundle_id)) else { return Err("bad name".into()) };
        // SAFETY: both are valid CFStrings for the duration of the call.
        let status = unsafe { LSSetDefaultRoleHandlerForContentType(u.0, ROLES_ALL, b.0) };
        if status == 0 { Ok(()) } else { Err(format!("macOS refused (error {status})")) }
    }
}
