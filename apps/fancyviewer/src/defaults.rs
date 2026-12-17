//! Settings → "Open with FancyViewer": one tick box per kind of file, six to a line. Ticking makes
//! FancyViewer the app that opens that kind on a double-click in Finder; unticking gives it back to the app
//! that had it before (remembered when it was ticked), else to Preview / QuickTime Player. The first box of
//! a line ticks or unticks the whole line.

use crate::{App, bold, colors};
use egui::RichText;
use std::time::{Duration, Instant};

/// FancyViewer's bundle identifier (lower case, as Launch Services reports it).
pub const OURS: &str = "io.github.criterball.fancyviewer";
const PREVIEW: &str = "com.apple.preview";
const QUICKTIME: &str = "com.apple.quicktimeplayerx";

/// (name shown, Uniform Type Identifier, is a video)
pub const KINDS: &[(&str, &str, bool)] = &[
    ("JPEG", "public.jpeg", false),
    ("PNG", "public.png", false),
    ("HEIC", "public.heic", false),
    ("HEIF", "public.heif", false),
    ("GIF", "com.compuserve.gif", false),
    ("WebP", "org.webmproject.webp", false),
    ("TIFF", "public.tiff", false),
    ("BMP", "com.microsoft.bmp", false),
    ("AVIF", "public.avif", false),
    ("JPEG XL", "public.jpeg-xl", false),
    ("JPEG 2000", "public.jpeg-2000", false),
    ("SVG", "public.svg-image", false),
    ("PSD", "com.adobe.photoshop-image", false),
    ("PSB", "com.adobe.photoshop-large-image", false),
    ("TGA", "com.truevision.tga-image", false),
    ("ICO", "com.microsoft.ico", false),
    ("DDS", "com.microsoft.dds", false),
    ("PBM / PPM", "public.pbm", false),
    ("OpenEXR", "com.ilm.openexr-image", false),
    ("HDR", "public.radiance", false),
    ("SGI", "com.sgi.sgi-image", false),
    ("DICOM", "org.nema.dicom", false),
    ("DNG", "com.adobe.raw-image", false),
    ("Canon CR2", "com.canon.cr2-raw-image", false),
    ("Canon CR3", "com.canon.cr3-raw-image", false),
    ("Nikon NEF", "com.nikon.raw-image", false),
    ("Sony ARW", "com.sony.arw-raw-image", false),
    ("Fujifilm RAF", "com.fuji.raw-image", false),
    ("Olympus ORF", "com.olympus.raw-image", false),
    ("Panasonic RW2", "com.panasonic.rw2-raw-image", false),
    ("STL", "public.standard-tesselated-geometry-format", false),
    ("3MF", "com.bambulab.3mf", false),
    ("OBJ", "public.geometry-definition-format", false),
    ("PLY", "public.polygon-file-format", false),
    ("glTF", "org.khronos.gltf", false),
    ("GLB", "org.khronos.glb", false),
    ("MP4", "public.mpeg-4", true),
    ("MOV", "com.apple.quicktime-movie", true),
    ("M4V", "com.apple.m4v-video", true),
    ("MKV", "org.matroska.mkv", true),
    ("WebM", "org.webmproject.webm", true),
    ("AVI", "public.avi", true),
    ("MTS / M2TS", "public.avchd-mpeg-2-transport-stream", true),
    ("TS", "public.mpeg-2-transport-stream", true),
    ("MPG", "public.mpeg", true),
    ("3GP", "public.3gpp", true),
];

/// What Finder does now, read again every few seconds while the card is shown.
#[derive(Default)]
pub struct State {
    ours: Vec<bool>,
    read_at: Option<Instant>,
    note: Option<String>,
}

impl State {
    fn refresh(&mut self) {
        self.ours = KINDS.iter().map(|k| fv_platform::default_app::get(k.1).as_deref() == Some(OURS)).collect();
        self.read_at = Some(Instant::now());
    }
}

/// Make FancyViewer open kind `i` (`on`), or give it back.
fn change(app: &mut App, i: usize, on: bool) -> Result<(), String> {
    let (name, uti, video) = KINDS[i];
    if on {
        if let Some(prev) = fv_platform::default_app::get(uti).filter(|p| p != OURS) {
            app.app_prefs.previous_apps.insert(uti.to_string(), prev);
        }
        fv_platform::default_app::set(uti, OURS)
    } else {
        let back = app.app_prefs.previous_apps.remove(uti).unwrap_or_else(|| {
            (if video { QUICKTIME } else { PREVIEW }).to_string()
        });
        fv_platform::default_app::set(uti, &back)
    }
    .map_err(|e| format!("{name}: {e}"))
}

pub fn card(app: &mut App, st: &mut State, ui: &mut egui::Ui) {
    if st.read_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
        st.refresh();
    }
    crate::shell::card(ui, |ui| {
        ui.label(RichText::new("Open with FancyViewer").font(bold(18.0)));
        ui.label(
            "Tick a kind of file to have FancyViewer open it when you double-click it in Finder. Untick it to give \
             it back to the app it had before. The first box of each line ticks or unticks the whole line.",
        );
        ui.add_space(6.0);
        let mut changes: Vec<(usize, bool)> = Vec::new();
        egui::Grid::new("open_with").num_columns(7).spacing([14.0, 6.0]).show(ui, |ui| {
            for (line, chunk) in KINDS.chunks(6).enumerate() {
                let first = line * 6;
                let idx = first..first + chunk.len();
                let all_on = idx.clone().all(|i| st.ours.get(i).copied().unwrap_or(false));
                let mut whole = all_on;
                let what = if chunk[0].2 { "videos" } else { "pictures" };
                if ui
                    .checkbox(&mut whole, RichText::new("All").color(colors::MUTED))
                    .on_hover_text(format!("Tick or untick every kind of {what} in this line"))
                    .changed()
                {
                    changes.extend(idx.clone().filter(|&i| st.ours.get(i).copied().unwrap_or(false) != whole).map(|i| (i, whole)));
                }
                for (k, i) in chunk.iter().zip(idx) {
                    let mut on = st.ours.get(i).copied().unwrap_or(false);
                    if ui.checkbox(&mut on, k.0).on_hover_text(k.1).changed() {
                        changes.push((i, on));
                    }
                }
                ui.end_row();
            }
        });
        if !changes.is_empty() {
            let errors: Vec<String> = changes.into_iter().filter_map(|(i, on)| change(app, i, on).err()).collect();
            crate::settings::save(&app.data_root, "app", &app.app_prefs);
            st.note = (!errors.is_empty()).then(|| errors.join("\n"));
            st.refresh();
        }
        if let Some(n) = &st.note {
            ui.colored_label(colors::RED, n);
        }
        ui.label(
            RichText::new(
                "Finder may take a moment to show the change. This works for the copy of FancyViewer in your \
                 Applications folder (or wherever macOS knows it from).",
            )
            .color(colors::MUTED)
            .small(),
        );
    });
}
