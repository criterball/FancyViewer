//! FancyViewer with a native Rust UI (egui): no WebView2, no browser engine.
//!
//! Prototype step 1 (2026-11-27): File browser (folder tree + thumbnail grid S/M/L) and viewer
//! (fit / zoom / pan / next / previous). Everything FancyViewer writes stays in `FancyViewerData`
//! beside the program. Start with a folder: `FancyViewer.exe D:\Photos`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod batchdlg;
mod turn;
mod defaults;
mod browse;
mod browser;
mod colorui;
mod compare;
mod createdlg;
mod data;
mod drive;
mod editor;
mod help;
mod histo;
mod icons;
mod infopanel;
mod loader;
mod marks;
mod player;
mod printdlg;
mod raster;
mod settings;
mod settingscr;
mod sheet;
mod shell;
mod slideshow;
mod viewer;
mod walldlg;

use browse::{Kind, Listing};
use egui::{Color32, FontId, Key, Rect, Vec2, vec2};
use loader::Loader;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// Most thumbnails kept on the graphics card at once (older ones are dropped and reloaded from the cache).
const MAX_THUMBS: usize = 1500;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThumbSize {
    S,
    M,
    L,
}

impl ThumbSize {
    /// Cell side in points.
    fn cell(self) -> f32 {
        match self {
            ThumbSize::S => 120.0,
            ThumbSize::M => 180.0,
            ThumbSize::L => 270.0,
        }
    }
    /// Cached thumbnail size (kept the same across versions, so old thumbnails stay valid).
    fn pixels(self) -> u32 {
        match self {
            ThumbSize::S | ThumbSize::M => fv_thumb::DEFAULT_SIZE,
            ThumbSize::L => 640,
        }
    }
}

/// Files handed to Photos for deletion, and how many Photos deleted.
type PhotosAnswer = (Vec<PathBuf>, Result<usize, String>);

pub enum Tex {
    Ready(egui::TextureHandle, Option<(u32, u32)>),
    Failed(String),
}

pub mod colors {
    use egui::Color32;
    pub const BG: Color32 = Color32::from_rgb(0x1f, 0x21, 0x24);
    pub const PANEL: Color32 = Color32::from_rgb(0x2a, 0x2d, 0x31);
    pub const CELL: Color32 = Color32::from_rgb(0x33, 0x36, 0x3b);
    pub const CELL_HOVER: Color32 = Color32::from_rgb(0x3d, 0x41, 0x47);
    pub const ACCENT: Color32 = Color32::from_rgb(0x3b, 0x82, 0xf6);
    pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
    pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa0, 0xa6);
    pub const RED: Color32 = Color32::from_rgb(0xc6, 0x28, 0x28);
    pub const FOLDER: Color32 = Color32::from_rgb(0xe8, 0xb5, 0x3c);
    pub const GREEN: Color32 = Color32::from_rgb(0x4a, 0xc2, 0x7a);
    /// Stars.
    pub const GOLD: Color32 = Color32::from_rgb(0xff, 0xc8, 0x3d);
    /// The tag mark.
    pub const TAG: Color32 = Color32::from_rgb(0x8a, 0xb4, 0xff);
    /// Work in progress (header chip).
    pub const AMBER: Color32 = Color32::from_rgb(0xf5, 0xa6, 0x23);
}

struct App {
    data_root: PathBuf,
    loader: Loader,
    textures: HashMap<loader::Key, Tex>,
    tex_order: VecDeque<loader::Key>,
    listing: Option<Listing>,
    error: Option<String>,
    back: Vec<PathBuf>,
    prefs: browser::Prefs,
    selected: Option<usize>,
    /// The picked items (several with Ctrl / Shift), and where a Shift range starts.
    picked: std::collections::BTreeSet<usize>,
    anchor: Option<usize>,
    forward: Vec<PathBuf>,
    /// Copied or cut items, waiting for Ctrl+V.
    clip: Option<(Vec<PathBuf>, fv_app::fileops::Mode)>,
    job: Option<browser::Job>,
    dialog: Option<browser::Dialog>,
    /// Sample photos for folder icons, and their worker channel.
    samples: HashMap<PathBuf, Vec<PathBuf>>,
    samples_tx: std::sync::mpsc::Sender<(PathBuf, Vec<PathBuf>)>,
    samples_rx: std::sync::mpsc::Receiver<(PathBuf, Vec<PathBuf>)>,
    /// Columns of the current view (for the arrow keys).
    cols: usize,
    ctx: egui::Context,
    /// Open the tree down to this folder (after navigating).
    tree_reveal: Option<PathBuf>,
    /// Bumped by "Collapse all": every tree row gets a fresh (closed) open/closed state.
    tree_gen: u32,
    /// Width the folder tree's rows need (measured while drawing; used for the next frame).
    tree_need: f32,
    tree_fit: f32,
    tree_left: f32,
    scroll_to: Option<usize>,
    last_scroll: (f32, f32),
    tree: HashMap<PathBuf, Vec<(String, PathBuf)>>,
    places: Vec<(&'static str, String, PathBuf)>,
    /// Drives other than the start-up disk (USB sticks and cards, network shares, disk images), kept up to date
    /// by a background thread every few seconds (a share that does not answer cannot freeze the window).
    drives: Vec<fv_platform::Volume>,
    drives_rx: Option<std::sync::mpsc::Receiver<Vec<fv_platform::Volume>>>,
    /// A drive being ejected: its name and macOS's answer.
    eject_rx: Option<std::sync::mpsc::Receiver<(String, Result<(), String>)>>,
    nav: Option<PathBuf>,
    viewer: Option<viewer::Viewer>,
    editor: editor::Editor,
    /// A message in the status bar (Undo results), with when it was shown.
    note: Option<(String, std::time::Instant)>,
    /// A running Undo (file operations block, so they run on a thread).
    undo_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// A deletion handed to Photos: the files asked for, and Photos' answer.
    photos_rx: Option<std::sync::mpsc::Receiver<PhotosAnswer>>,
    /// Test driver (only with FANCYVIEWER_DRIVE set).
    driver: Option<drive::Driver>,
    /// The video playing in the viewer.
    player: Option<player::Player>,
    /// The animated GIF / WebP playing in the viewer.
    anim: Option<anim::Anim>,
    /// The 3D model shown in the viewer (turned by dragging).
    turner: Option<turn::Turner>,
    slideshow: Option<slideshow::Slideshow>,
    /// Compare 2–4 pictures side by side (P).
    compare: Option<compare::Compare>,
    /// Stars and tags of the shown folder, and the browser's filters (this session only).
    marks: marks::Marks,
    star_filter: marks::StarFilter,
    name_filter: String,
    /// Stars changed while the viewer was open: filter and sort again once it closes.
    refilter_pending: bool,
    /// Histograms of viewer previews (Ctrl+H), and whether the box is shown.
    hists: HashMap<PathBuf, Box<histo::Histo>>,
    /// The screen shown (the File browser is the start screen).
    pub screen: shell::Screen,
    /// The "Exit anyway?" question is open / the user said yes.
    exit_ask: bool,
    exit_ok: bool,
    pub settings_scr: settingscr::SettingsScr,
    /// Text size and cache limit (`settingspp.json`).
    pub app_prefs: settingscr::AppPrefs,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, data: data::DataDirs, start: Option<PathBuf>) -> Self {
        style(&cc.egui_ctx);
        let mut places: Vec<(&'static str, String, PathBuf)> = fv_platform::known_folders()
            .into_iter()
            .map(|k| {
                let (icon, name) = match k.id {
                    "pictures" => (icons::PICTURES, "Pictures"),
                    "desktop" => (icons::DESKTOP, "Desktop"),
                    "downloads" => (icons::DOWNLOADS, "Downloads"),
                    "videos" => (icons::VIDEOS, "Videos"),
                    "documents" => (icons::DOCUMENTS, "Documents"),
                    "home" => (icons::HOME, "My folder"),
                    other => (icons::FOLDER, other),
                };
                (icon, name.to_string(), k.path)
            })
            .collect();
        // The Photos app's library (or libraries) in Pictures, as one place each: view only.
        if let Some(pics) = places.iter().find(|p| p.1 == "Pictures").map(|p| p.2.clone())
            && let Ok(rd) = std::fs::read_dir(&pics)
        {
            let mut libs: Vec<PathBuf> =
                rd.flatten().map(|d| d.path()).filter(|p| browse::is_photos_library(p)).collect();
            libs.sort();
            for lib in libs {
                let name = lib.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                places.insert(1, (icons::PICTURES, name, lib));
            }
        }
        let (samples_tx, samples_rx) = std::sync::mpsc::channel();
        let data_root = data.root.clone();
        let mut app = Self {
            data_root,
            loader: Loader::new(data.cache, cc.egui_ctx.clone()),
            textures: HashMap::new(),
            tex_order: VecDeque::new(),
            listing: None,
            error: None,
            back: Vec::new(),
            prefs: settings::load(&data.root, "browser"),
            selected: None,
            picked: Default::default(),
            anchor: None,
            forward: Vec::new(),
            clip: None,
            job: None,
            dialog: None,
            samples: HashMap::new(),
            samples_tx,
            samples_rx,
            cols: 1,
            ctx: cc.egui_ctx.clone(),
            tree_reveal: None,
            tree_need: 0.0,
            tree_fit: 0.0,
            tree_left: 0.0,
            tree_gen: 0,
            scroll_to: None,
            last_scroll: (0.0, 0.0),
            tree: HashMap::new(),
            places,
            drives: Vec::new(),
            drives_rx: Some(watch_drives(cc.egui_ctx.clone())),
            eject_rx: None,
            nav: None,
            viewer: None,
            editor: editor::Editor::new(cc.egui_ctx.clone()),
            note: None,
            undo_rx: None,
            photos_rx: None,
            driver: drive::Driver::from_env(),
            player: None,
            anim: None,
            turner: None,
            slideshow: None,
            compare: None,
            marks: marks::Marks::new(&data.root),
            star_filter: marks::StarFilter::Any,
            name_filter: String::new(),
            refilter_pending: false,
            hists: HashMap::new(),
            screen: shell::Screen::Browse,
            exit_ask: false,
            exit_ok: false,
            settings_scr: Default::default(),
            app_prefs: settings::load(&data.root, "app"),
        };
        cc.egui_ctx.set_zoom_factor(app.app_prefs.zoom.clamp(0.8, 1.6));
        settingscr::trim_later(app.loader_cache(), app.app_prefs.cache_limit_mb);
        // The folder named on the command line, else (when the setting is on) the one open last time.
        let last = app.prefs.last_folder.clone().filter(|p| app.app_prefs.remember_folder && p.is_dir());
        match start {
            Some(p) if p.is_file() => app.open_path(&p),
            Some(p) => app.open_folder(&p, false),
            None => {
                if let Some(p) = last {
                    app.open_folder(&p, false);
                }
            }
        }
        // The tree starts closed: it is not unfolded down to that folder.
        app.tree_reveal = None;
        let ctx = cc.egui_ctx.clone();
        fv_platform::opened::set_waker(move || ctx.request_repaint());
        app
    }

    /// Pictures of the Photos library are deleted by Photos itself: macOS asks the user, and they go to
    /// Photos' Recently Deleted album (nothing in the library's folder is touched by FancyViewer).
    pub(crate) fn photos_delete(&mut self, items: Vec<PathBuf>, ctx: &egui::Context) {
        if self.photos_rx.is_some() {
            return;
        }
        let mut uuids: Vec<String> = items.iter().filter_map(|p| fv_platform::photos::uuid_of(p)).collect();
        uuids.sort();
        uuids.dedup();
        if uuids.is_empty() {
            self.note = Some(("Only pictures and videos of the library can be deleted.".into(), std::time::Instant::now()));
            return;
        }
        self.note = Some(("Asking Photos to delete…".into(), std::time::Instant::now()));
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = fv_platform::photos::delete(&uuids);
            let _ = tx.send((items, r));
            ctx.request_repaint();
        });
        self.photos_rx = Some(rx);
    }

    fn photos_answer(&mut self) {
        let Some(Ok((items, r))) = self.photos_rx.as_ref().map(|rx| rx.try_recv()) else { return };
        self.photos_rx = None;
        let msg = match r {
            Ok(n) => {
                let gone: std::collections::HashSet<String> =
                    items.iter().filter_map(|p| fv_platform::photos::uuid_of(p)).collect();
                let keep = |e: &browse::Entry| fv_platform::photos::uuid_of(&e.path).is_none_or(|u| !gone.contains(&u));
                if let Some(l) = &mut self.listing {
                    l.all.retain(keep);
                    l.entries.retain(keep);
                }
                self.selected = None;
                self.picked.clear();
                format!(
                    "{n} {} moved to \"Recently Deleted\" in Photos (they can be recovered there for 30 days).",
                    if n == 1 { "picture" } else { "pictures" }
                )
            }
            Err(e) => e,
        };
        self.note = Some((msg, std::time::Instant::now()));
    }

    /// A file or folder the system asked us to open (Finder, Open With, the Dock icon): a folder is shown in
    /// the browser, a picture or video in the full-screen viewer.
    fn open_path(&mut self, p: &Path) {
        if p.is_dir() {
            self.viewer = None;
            self.open_folder(p, true);
            return;
        }
        let Some(dir) = p.parent() else { return };
        self.viewer = None;
        self.open_folder(dir, true);
        let i = self.listing.as_ref().and_then(|l| l.entries.iter().position(|e| e.path == p));
        match i {
            Some(i) => {
                self.selected = Some(i);
                self.anchor = Some(i);
                self.picked = [i].into();
                self.open_entry(i);
            }
            None => self.note = Some(("That file is hidden by the filter in use.".into(), std::time::Instant::now())),
        }
        self.screen = shell::Screen::Browse;
    }

    fn open_folder(&mut self, p: &Path, remember: bool) {
        match browse::list(p, self.prefs.hidden) {
            Ok(l) => {
                if remember && let Some(cur) = &self.listing {
                    self.back.push(cur.path.clone());
                    self.forward.clear();
                }
                self.loader.new_generation();
                self.tree_reveal = Some(l.path.clone());
                self.prefs.last_folder = Some(l.path.clone());
                crate::settings::save(&self.data_root, "browser", &self.prefs);
                if browse::is_photos_library(&l.path) {
                    self.note = Some((
                        format!(
                            "Photos library: {} pictures and videos, shown by date taken. FancyViewer does not change \
                             files here; Delete asks Photos to delete. To edit one, copy it to another folder first.",
                            l.all.len()
                        ),
                        std::time::Instant::now(),
                    ));
                }
                self.listing = Some(l);
                self.name_filter.clear();
                self.picked.clear();
                self.sort_listing();
                self.load_marks();
                let empty = self.listing.as_ref().is_none_or(|l| l.entries.is_empty());
                self.selected = if empty { None } else { Some(0) };
                self.anchor = self.selected;
                self.scroll_to = Some(0);
                self.error = None;
                self.viewer = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// ⌫ in the viewer, confirmed: the picture goes to the Trash and the next one is shown (the one before
    /// when it was the last; back to the browser when none is left).
    fn viewer_trash(&mut self, mut v: viewer::Viewer, path: PathBuf) {
        if let Err(e) = fv_app::fileops::delete(std::slice::from_ref(&path), false) {
            v.tell(format!("Could not move it to the Trash: {e}"));
            self.viewer = Some(v);
            return;
        }
        self.forget_pictures(&path);
        self.reload_listing(None);
        let shown: Vec<usize> = self
            .listing
            .as_ref()
            .map(|l| l.entries.iter().enumerate().filter(|(_, e)| e.kind.viewable()).map(|(i, _)| i).collect())
            .unwrap_or_default();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match shown.iter().copied().find(|&i| i >= v.index).or(shown.last().copied()) {
            Some(i) => {
                v.index = i;
                v.tell(format!("“{name}” moved to the Trash (Cmd+Z in the browser brings it back)."));
                self.viewer = Some(v);
            }
            None => {
                self.note = Some((
                    format!("“{name}” moved to the Trash. There are no more pictures in this folder."),
                    std::time::Instant::now(),
                ));
            }
        }
    }

    /// ↑ / ↓ in the viewer: open the folder above / below this one that has pictures, at its first picture.
    fn viewer_folder_step(&mut self, mut v: viewer::Viewer, by: isize) {
        let next = self.listing.as_ref().and_then(|l| browse::sibling_with_pictures(&l.path, by, self.prefs.hidden));
        let Some(next) = next else {
            v.tell(if by < 0 {
                "No folder with pictures above this one."
            } else {
                "No folder with pictures below this one."
            });
            self.viewer = Some(v);
            return;
        };
        self.open_folder(&next, true);
        let first = self.listing.as_ref().and_then(|l| l.entries.iter().position(|e| e.kind.viewable()));
        let name = next.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match first {
            Some(i) => {
                v.enter_folder(i, &name);
                self.viewer = Some(v);
            }
            // Filtered out (stars or a name filter): stay in the browser, in the new folder.
            None => {
                self.note =
                    Some((format!("Nothing to show in “{name}” with the current filter."), std::time::Instant::now()))
            }
        }
    }

    /// A file changed on disk (saved over, undone): drop its pictures so they load fresh.
    pub fn forget_pictures(&mut self, p: &Path) {
        self.textures.retain(|k, _| k.path != p);
        self.tex_order.retain(|k| k.path != p);
    }

    /// List the shown folder again (files were added or changed); returns the new index of `keep`.
    pub fn reload_listing(&mut self, keep: Option<&Path>) -> Option<usize> {
        let path = self.listing.as_ref()?.path.clone();
        let l = browse::list(&path, self.prefs.hidden).ok()?;
        let sel = self.selected.and_then(|i| self.listing.as_ref()?.entries.get(i).map(|e| e.path.clone()));
        self.listing = Some(l);
        self.picked.clear();
        self.selected = None;
        self.sort_listing();
        self.load_marks();
        let empty = self.listing.as_ref().is_none_or(|l| l.entries.is_empty());
        let find = |p: &Path| self.listing.as_ref()?.entries.iter().position(|e| e.path == p);
        self.selected = sel.as_deref().and_then(find).or(if empty { None } else { Some(0) });
        self.anchor = self.selected;
        keep.and_then(find)
    }

    /// Read the stars of the shown folder's photos (worker thread).
    fn load_marks(&mut self) {
        let Some(l) = &self.listing else { return };
        let files: Vec<PathBuf> =
            l.all.iter().filter(|e| matches!(e.kind, Kind::Image | Kind::Raw)).map(|e| e.path.clone()).collect();
        let folder = l.path.clone();
        self.marks.load(&folder, files, &self.ctx);
    }

    /// The slideshow of the shown folder's photos and videos, starting at entry `start`.
    pub fn start_slideshow(&mut self, start: usize) {
        let Some(l) = &self.listing else { return };
        let items: Vec<browse::Entry> =
            l.entries.iter().filter(|e| matches!(e.kind, Kind::Image | Kind::Raw | Kind::Video)).cloned().collect();
        if items.is_empty() {
            self.note = Some(("No photos or videos here for a slideshow.".into(), std::time::Instant::now()));
            return;
        }
        let first = l.entries.get(start).and_then(|e| items.iter().position(|x| x.path == e.path)).unwrap_or(0);
        self.slideshow = Some(slideshow::Slideshow::new(items, first, settings::load(&self.data_root, "slideshow")));
    }

    /// For the test driver: what the app shows right now.
    fn write_state(&self) {
        let Some(d) = &self.driver else { return };
        let mut lines: Vec<String> = Vec::new();
        lines.push(format!("screen={:?}", self.screen));
        lines.push(format!("exit_ask={}", self.exit_ask));
        lines.push(format!("tree_gen={} zoom={}", self.tree_gen, self.app_prefs.zoom));
        if let Some(l) = &self.listing {
            lines.push(format!("folder={}", browse::shown(&l.path)));
            lines.push(format!("entries={}", l.entries.len()));
            if let Some(e) = self.selected.and_then(|i| l.entries.get(i)) {
                lines.push(format!("selected={}", e.name));
            }
            lines.push(format!("picked={}", self.picked_entries().len()));
            lines.push(format!("view={:?} sort={:?} desc={}", self.prefs.view, self.prefs.sort, self.prefs.desc));
            lines.push(format!("dialog={}", self.dialog.is_some()));
            lines.push(format!("all={} filter={:?} name_filter={}", l.all.len(), self.star_filter, self.name_filter));
            if let Some(e) = self.selected.and_then(|i| l.entries.get(i)) {
                lines.push(format!(
                    "selected.stars={:?} selected.tagged={}",
                    self.marks.stars(&e.path),
                    self.marks.tagged(&e.path)
                ));
            }
            let rated: Vec<String> = l
                .entries
                .iter()
                .filter_map(|e| self.marks.stars(&e.path).filter(|&n| n > 0).map(|n| format!("{}:{n}", e.name)))
                .collect();
            lines.push(format!("rated={}", rated.join(",")));
            lines.push(format!("marks.loading={}", self.marks.loading));
            lines.push(format!("job={}", self.job.is_some()));
        }
        match &self.viewer {
            Some(v) => {
                let name = self
                    .listing
                    .as_ref()
                    .and_then(|l| l.entries.get(v.index))
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                lines.push("viewer=open".into());
                lines.push(format!("showing={name}"));
            }
            None => lines.push("viewer=closed".into()),
        }
        if let Some(st) = &self.editor.state {
            lines.push(format!("edit.size={}x{}", st.width, st.height));
            lines.push(format!("edit.out={}x{}", st.out_width, st.out_height));
            lines.push(format!("edit.edits={}", st.edits));
            lines.push(format!("edit.dirty={}", self.editor.dirty()));
            lines.push(format!("edit.lossless={}", st.lossless));
            lines.push(format!("edit.effects={}", st.has_effects));
            lines.push(format!("edit.watermark={:?}", st.watermark));
        }
        lines.push(format!("edit.tool={}", self.editor.tool_name()));
        lines.push(format!("edit.busy={}", self.editor.busy()));
        if let Some(p) = &self.player {
            lines.push(format!("video.time={:.2}", p.shown));
            lines.push(format!("video.duration={:.2}", p.duration()));
            lines.push(format!("video.paused={}", p.paused));
            lines.push(format!("video.ended={}", p.ended));
            lines.push(format!("video.frame={:?}", p.tex.as_ref().map(|t| t.size())));
        }
        if let Some(s) = &self.slideshow {
            lines.push(s.state_text());
        }
        if let Some(c) = &self.compare {
            lines.push(c.state_text());
        }
        if let Some((n, _)) = &self.note {
            lines.push(format!("note={n}"));
        }
        let _ = std::fs::write(d.out_file(), lines.join("\n") + "\n");
    }

    /// A new list of drives. When the folder shown was on a drive that went away (unplugged or ejected),
    /// go to Pictures instead of showing a folder that is no longer there.
    fn drives_changed(&mut self, now: Vec<fv_platform::Volume>) {
        let gone: Vec<fv_platform::Volume> =
            self.drives.iter().filter(|d| !now.iter().any(|n| n.path == d.path)).cloned().collect();
        self.drives = now;
        let shown = self.listing.as_ref().map(|l| l.path.clone());
        if let Some(d) = gone.iter().find(|d| shown.as_ref().is_some_and(|p| p.starts_with(&d.path))) {
            let name = if d.label.is_empty() { d.path.display().to_string() } else { d.label.clone() };
            let home = fv_platform::known_folders().into_iter().next().map(|k| k.path);
            if let Some(h) = home {
                self.nav = Some(h);
            }
            if self.eject_rx.is_none() {
                self.note = Some((format!("“{name}” is no longer connected."), std::time::Instant::now()));
            }
        }
        for d in &gone {
            self.tree.retain(|p, _| !p.starts_with(&d.path));
        }
    }

    /// Eject a drive (right-click it under Places) on a worker thread.
    fn eject(&mut self, path: &Path, ctx: &egui::Context) {
        let Some(v) = self.drives.iter().find(|d| d.path == path).cloned() else { return };
        if self.eject_rx.is_some() {
            return;
        }
        let name = if v.label.is_empty() { v.path.display().to_string() } else { v.label.clone() };
        // Nothing of ours may hold the drive: leave it first.
        if self.listing.as_ref().is_some_and(|l| l.path.starts_with(&v.path))
            && let Some(h) = fv_platform::known_folders().into_iter().next()
        {
            self.nav = Some(h.path);
        }
        self.note = Some((format!("Ejecting “{name}”…"), std::time::Instant::now()));
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Give the folder change a moment so its listing no longer holds the drive.
            std::thread::sleep(std::time::Duration::from_millis(300));
            let _ = tx.send((name, fv_platform::eject(&v)));
            ctx.request_repaint();
        });
        self.eject_rx = Some(rx);
    }

    /// Ctrl+Z in the browser: undo the newest file operation (a save, a copy …) on a worker thread.
    fn start_undo(&mut self, ctx: &egui::Context) {
        if self.undo_rx.is_some() {
            return;
        }
        let Some(label) = fv_app::fileops::last_undo() else {
            self.note = Some(("Nothing to undo.".into(), std::time::Instant::now()));
            return;
        };
        self.note = Some((format!("Undoing: {label}…"), std::time::Instant::now()));
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fv_app::fileops::undo());
            ctx.request_repaint();
        });
        self.undo_rx = Some(rx);
    }

    /// Picture for `key` if loaded; asks the loader otherwise.
    pub fn texture(&mut self, key: &loader::Key) -> Option<&Tex> {
        if !self.textures.contains_key(key) {
            self.loader.request(key.clone());
            return None;
        }
        self.textures.get(key)
    }

    fn take_finished(&mut self, ctx: &egui::Context) {
        for d in self.loader.finished() {
            let tex = match d.result {
                Ok(mut p) => {
                    if let Some(h) = p.hist.take() {
                        if self.hists.len() > 64 {
                            self.hists.clear();
                        }
                        self.hists.insert(d.key.path.clone(), h);
                    }
                    let img = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba);
                    let name = format!("{}@{}", d.key.path.display(), d.key.size);
                    Tex::Ready(ctx.load_texture(name, img, egui::TextureOptions::LINEAR), p.original)
                }
                Err(e) => Tex::Failed(e),
            };
            if !d.key.full {
                self.tex_order.push_back(d.key.clone());
            }
            self.textures.insert(d.key, tex);
        }
        while self.tex_order.len() > MAX_THUMBS {
            if let Some(k) = self.tex_order.pop_front() {
                self.textures.remove(&k);
            }
        }
        // Keep at most a few full-size pictures (the one shown and its neighbours).
        let mut keep: Vec<PathBuf> =
            self.viewer.as_ref().map(|v| v.neighbours(self.listing.as_ref())).unwrap_or_default();
        if let Some(c) = &self.compare {
            keep.extend(c.paths());
        }
        self.textures.retain(|k, _| !k.full || keep.contains(&k.path));
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(d) = &mut self.driver {
            // Keep running while covered by other windows (the user keeps working during a test).
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            d.feed(raw, ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.driver.as_ref().is_some_and(|d| d.want_state) {
            self.write_state();
        }
        self.take_finished(&ctx);
        self.photos_answer();
        if let Some(d) = self.drives_rx.as_ref().and_then(|rx| rx.try_iter().last()) {
            self.drives_changed(d);
        }
        if let Some((name, r)) = self.eject_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.eject_rx = None;
            let msg = match r {
                Ok(()) => format!("“{name}” was ejected: it can be unplugged now."),
                Err(e) => format!("Could not eject “{name}”: {e}"),
            };
            self.note = Some((msg, std::time::Instant::now()));
        }
        // Files sent by Finder (the last one is shown when several come at once).
        if let Some(p) = fv_platform::opened::take().pop() {
            self.open_path(&p);
        }
        self.guard_close(&ctx);
        self.remember_layout(&ctx);
        self.exit_question(&ctx);
        if self.marks.poll() {
            self.refilter_pending = true;
        }
        if self.refilter_pending && self.viewer.is_none() && self.slideshow.is_none() {
            self.refilter_pending = false;
            if self.star_filter != marks::StarFilter::Any || self.prefs.sort == browser::SortBy::Stars {
                self.sort_listing();
            }
        }
        if let Some(p) = self.nav.take() {
            self.open_folder(&p, true);
        }
        // The slideshow takes the whole window while it runs.
        if self.slideshow.is_some() {
            let mut s = self.slideshow.take();
            if let Some(slideshow::Outcome::Closed(last)) = s.as_mut().map(|s| s.show(ui, self)) {
                // Show where it ended: in the viewer if that is open, else selected in the browser.
                if let Some(i) = last.and_then(|p| self.listing.as_ref()?.entries.iter().position(|e| e.path == p)) {
                    match &mut self.viewer {
                        Some(v) => v.index = i,
                        None => {
                            self.selected = Some(i);
                            self.scroll_to = Some(i);
                        }
                    }
                }
            } else {
                self.slideshow = s;
            }
            return;
        }
        if let Some(mut c) = self.compare.take() {
            if c.show(ui, self) {
                self.compare = Some(c);
            }
            return;
        }
        if self.viewer.is_some() {
            let mut v = self.viewer.take();
            let keep = v.as_mut().is_some_and(|v| v.show(ui, self));
            if keep {
                let step = v.as_mut().and_then(|v| v.folder_step.take());
                let trash = v.as_mut().and_then(|v| v.trash.take());
                match (v, step, trash) {
                    (Some(v), _, Some(p)) => self.viewer_trash(v, p),
                    (Some(v), Some(by), _) => self.viewer_folder_step(v, by),
                    (v, _, _) => self.viewer = v,
                }
            } else if let Some(v) = v {
                self.selected = Some(v.index);
                self.scroll_to = Some(v.index);
            }
            return;
        }
        self.global_keys(&ctx);
        if self.screen != shell::Screen::Browse {
            self.screen_ui(ui, &ctx);
            return;
        }
        if self.dialog.is_none()
            && !ctx.text_edit_focused()
            && ui.input(|i| pressed(i, Key::Z).is_some_and(|m| m.command))
        {
            self.start_undo(&ctx);
        }
        if let Some(r) = self.undo_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.undo_rx = None;
            let msg = r.unwrap_or_else(|e| format!("Could not undo: {e}"));
            self.note = Some((msg, std::time::Instant::now()));
            let keep = self.selected.and_then(|i| self.listing.as_ref()?.entries.get(i).map(|e| e.path.clone()));
            if let Some(p) = &keep {
                self.forget_pictures(p);
            }
            self.reload_listing(keep.as_deref());
            self.textures.clear(); // files may have changed back: load every picture fresh
            self.tex_order.clear();
        }
        self.browser_ui(ui, &ctx);
    }
}

/// `size` scaled to fill `area` as far as it goes while staying whole (small photos are enlarged), centred.
pub fn fit_fill(size: Vec2, area: Rect) -> Rect {
    let s = (area.width() / size.x).min(area.height() / size.y);
    Rect::from_center_size(area.center(), size * s)
}

/// `size` scaled to fit inside `area`, centred (never enlarged).
pub fn fit(size: Vec2, area: Rect) -> Rect {
    let s = (area.width() / size.x).min(area.height() / size.y).min(1.0);
    Rect::from_center_size(area.center(), size * s)
}

/// The FancyViewer UI font (Inter + Tabler icons, built by fonts/build_font.py) first; egui's own fonts
/// stay behind it as a fallback. Embedded in the exe: nothing to install, nothing read from the Mac.
fn fonts(ctx: &egui::Context) {
    use egui::{FontData, FontFamily};
    use std::sync::Arc;
    let mut f = egui::FontDefinitions::default();
    f.font_data
        .insert("cs-ui".into(), Arc::new(FontData::from_static(include_bytes!("../fonts/FancyViewerUI-Regular.ttf"))));
    f.font_data.insert(
        "cs-ui-semibold".into(),
        Arc::new(FontData::from_static(include_bytes!("../fonts/FancyViewerUI-SemiBold.ttf"))),
    );
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(p) = f.families.get_mut(&FontFamily::Proportional) {
        p.insert(0, "cs-ui".into());
    }
    let mut bold = vec!["cs-ui-semibold".to_string()];
    bold.extend(fallback);
    f.families.insert(FontFamily::Name(BOLD.into()), bold);
    ctx.set_fonts(f);
}

/// Font family name of the SemiBold weight (headings, buttons that matter).
pub const BOLD: &str = "bold";

pub fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(BOLD.into()))
}

fn style(ctx: &egui::Context) {
    fonts(ctx);
    // Text size is FancyViewer's own setting (Cmd+= / Cmd+−, A− / A+, Settings), saved between runs: egui's
    // built-in keyboard zoom would change it a second time without saving.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_visuals(egui::Visuals::dark());
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles.insert(Body, FontId::proportional(16.0));
        s.text_styles.insert(Button, FontId::proportional(16.0));
        s.text_styles.insert(Small, FontId::proportional(13.0));
        s.text_styles.insert(Heading, bold(22.0));
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.visuals.panel_fill = colors::PANEL;
        s.visuals.selection.bg_fill = colors::ACCENT;
        s.visuals.override_text_color = Some(colors::TEXT);
    });
}

/// Look at the drives every 3 seconds; send the list when it changed.
fn watch_drives(ctx: egui::Context) -> std::sync::mpsc::Receiver<Vec<fv_platform::Volume>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("drives".into())
        .spawn(move || {
            let mut last: Option<Vec<(PathBuf, fv_platform::VolumeKind)>> = None;
            loop {
                let now: Vec<fv_platform::Volume> =
                    fv_platform::volumes().into_iter().filter(|v| v.path != Path::new("/")).collect();
                let key: Vec<_> = now.iter().map(|v| (v.path.clone(), v.kind)).collect();
                if last.as_ref() != Some(&key) {
                    last = Some(key);
                    if tx.send(now).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        })
        .ok();
    rx
}

fn main() -> eframe::Result {
    // Started as the video-thumbnail helper (a short-lived copy of this program; a damaged video cannot
    // crash the app)? Then do that and end; otherwise register this program as the helper.
    if let Some(code) = fv_thumb::video_helper_main() {
        std::process::exit(code);
    }
    let start = std::env::args_os().nth(1).map(PathBuf::from);
    let data = data::data_dirs();
    // The window where it was last time (its size and position are saved when FancyViewer closes).
    let saved: Option<[f32; 4]> =
        data.as_ref().ok().and_then(|d| settings::load::<settingscr::AppPrefs>(&d.root, "app").window);
    let mut viewport = egui::ViewportBuilder::default().with_title("FancyViewer").with_min_inner_size([800.0, 500.0]);
    viewport = match saved.filter(|w| w[2] >= 400.0 && w[3] >= 300.0) {
        Some([x, y, w, h]) => viewport.with_inner_size([w, h]).with_position([x, y]),
        None => viewport.with_inner_size([1280.0, 800.0]),
    };
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    if start.as_deref() == Some(Path::new("--icons")) {
        return eframe::run_native(
            "FancyViewer",
            options,
            Box::new(|cc| {
                style(&cc.egui_ctx);
                Ok(Box::new(sheet::Sheet))
            }),
        );
    }
    if let Ok(d) = &data {
        install_crash_log(d.root.join("logs"));
    }
    match data {
        Ok(d) => {
            // Our own event loop, so the handler for files opened from Finder is in place before the app has
            // finished starting (a picture double-clicked while FancyViewer was closed arrives then).
            let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
                .build()
                .map_err(eframe::Error::WinitEventLoop)?;
            fv_platform::opened::install();
            let mut app = eframe::create_native(
                "FancyViewer",
                options,
                Box::new(move |cc| Ok(Box::new(App::new(cc, d, start)))),
                &event_loop,
            );
            event_loop.run_app(&mut app).map_err(eframe::Error::WinitEventLoop)
        }
        Err(msg) => eframe::run_native(
            "FancyViewer",
            options,
            Box::new(move |cc| {
                style(&cc.egui_ctx);
                Ok(Box::new(Fatal(msg)))
            }),
        ),
    }
}

/// Write panics to `FancyViewerData\logs\crash.log` (the window app has no console), so a problem can be found
/// later. Nothing leaves the Mac.
fn install_crash_log(dir: PathBuf) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
            use std::io::Write;
            let _ = writeln!(
                f,
                "[{}] FancyViewer {} panicked in thread '{}': {info}
{}
",
                fv_app::now_unix(),
                env!("CARGO_PKG_VERSION"),
                std::thread::current().name().unwrap_or("?"),
                std::backtrace::Backtrace::force_capture()
            );
        }
        default(info);
    }));
}

/// Shown instead of the app when the FancyViewer folder cannot be written.
struct Fatal(String);

impl eframe::App for Fatal {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(40.0);
            ui.heading("FancyViewer cannot start here");
            ui.add_space(12.0);
            ui.label(&self.0);
            ui.add_space(20.0);
            if ui
                .add(egui::Button::new(egui::RichText::new("  Exit  ").color(Color32::WHITE)).fill(colors::RED))
                .clicked()
            {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

/// Was `key` pressed this frame, and with which modifiers (taken from the key event itself, not from the
/// modifier state at the end of the frame, which can differ when keys come fast)?
pub fn pressed(i: &egui::InputState, key: Key) -> Option<egui::Modifiers> {
    i.events.iter().find_map(|e| match e {
        egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key => Some(*modifiers),
        _ => None,
    })
}
