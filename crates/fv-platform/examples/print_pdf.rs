//! Open the macOS Print dialog for a PDF, like FancyViewer's Print… does:
//! `cargo run -p fv-platform --example print_pdf -- <file.pdf>`.
fn main() {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit_03::{NSApplication, NSApplicationActivationPolicy};
        let mtm = objc2_06::MainThreadMarker::new().expect("main thread");
        // A program of its own needs an application object to show windows (FancyViewer has one).
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        let p = std::path::PathBuf::from(std::env::args().nth(1).expect("a PDF file"));
        println!("{:?}", fv_platform::print::print_pdf(&p, "FancyViewer test"));
    }
}
