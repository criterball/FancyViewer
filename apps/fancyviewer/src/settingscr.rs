//! Settings, like the Tauri app's: text size, this computer and the local AI parts (download with progress and
//! Stop, use a file you already have, delete), the thumbnail cache (size limit, tidy, empty, make thumbnails in
//! advance), a copy on a USB stick, and the one-time move of an older FancyViewer's files. Everything is saved
//! in `FancyViewerData\settings\app.json`.
//!
//! Not moved over (yet): the colour themes and the font choice of the Tauri app — the native app has one dark
//! look and the built-in FancyViewer font.

use crate::shell::plural;
use crate::shell::{self, bytes, card, page};
use crate::{App, bold, colors, icons};
use egui::{Color32, Key, RichText, Stroke};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Text sizes: (label, zoom).
pub const SIZES: [(&str, f32); 4] = [("Small", 0.9), ("Normal", 1.0), ("Large", 1.15), ("Extra large", 1.3)];
/// Cache limits in MB (0 = no limit).
const LIMITS: [(u64, &str); 6] =
    [(0, "no limit"), (500, "500 MB"), (1000, "1 GB"), (2000, "2 GB"), (5000, "5 GB"), (10000, "10 GB")];

/// How the full-screen viewer first shows a picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewSize {
    /// Big pictures are made smaller to fit; small ones stay at their real size.
    #[default]
    ShrinkOnly,
    /// Every picture fills the screen: the longer side touches the edge (small ones are enlarged).
    Fill,
    /// Every picture at its real size, pixel for pixel (big ones go past the edges; drag to look around).
    Real,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPrefs {
    pub zoom: f32,
    pub cache_limit_mb: u64,
    /// Open the folder of last time at start-up (off: start with nothing open).
    pub remember_folder: bool,
    /// The window's position and size when FancyViewer was last closed: x, y, width, height (points).
    pub window: Option<[f32; 4]>,
    /// The most the folder tree may widen to fit its names, in points (set by dragging its edge).
    pub tree_max: f32,
    /// How the full-screen viewer first shows a picture.
    pub view_size: ViewSize,
    /// Ask before moving files to the Trash with the Delete key (deleting permanently always asks).
    pub ask_before_trash: bool,
    /// For each kind of file FancyViewer was made the default for: the app that had it before (to give back).
    pub previous_apps: std::collections::BTreeMap<String, String>,
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            cache_limit_mb: 2000,
            remember_folder: false,
            window: None,
            tree_max: 360.0,
            view_size: ViewSize::ShrinkOnly,
            previous_apps: Default::default(),
            ask_before_trash: true,
        }
    }
}

enum Msg {
    Info(usize, u64),
    Removed(String),
    Progress(usize, usize, String),
    Prescanned(Result<fv_app::thumbcache::Prescan, String>),
}

/// The screen's own state (the AI state lives in the app: it outlives the screen).
pub struct SettingsScr {
    cache: Option<(usize, u64)>,
    note: Option<String>,
    folder: String,
    deep: bool,
    previews: bool,
    prescan: Option<(usize, usize, String)>,
    cancel: Arc<AtomicBool>,
    ask: Option<Ask>,
    open_with: crate::defaults::State,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

enum Ask {
    Empty,
}

impl Default for SettingsScr {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            cache: None,
            note: None,
            folder: String::new(),
            deep: true,
            previews: false,
            open_with: Default::default(),
            prescan: None,
            cancel: Arc::new(AtomicBool::new(false)),
            ask: None,
            tx,
            rx,
        }
    }
}

impl SettingsScr {
    pub fn busy(&self) -> bool {
        self.prescan.is_some()
    }

    /// Fill in the folder for "Make thumbnails now" (right-click a folder).
    pub fn start_with(&mut self, folder: PathBuf) {
        if self.prescan.is_none() {
            self.folder = folder.display().to_string();
            self.note = Some("Choose the sizes below, then “Make thumbnails now”.".into());
        }
    }

    /// Count the thumbnails again (Settings was opened).
    pub fn refresh(&mut self) {
        if self.prescan.is_none() {
            self.cache = None;
        }
    }

    fn poll(&mut self) {
        for m in self.rx.try_iter().collect::<Vec<_>>() {
            match m {
                Msg::Info(n, b) => self.cache = Some((n, b)),
                Msg::Removed(t) => {
                    self.note = Some(t);
                    self.cache = None;
                }
                Msg::Progress(d, t, n) => self.prescan = Some((d, t, n)),
                Msg::Prescanned(r) => {
                    self.prescan = None;
                    self.cache = None;
                    self.note = Some(match r {
                        Ok(p) if p.photos == 0 => "There are no photos or videos in this folder.".into(),
                        Ok(p) => {
                            let mut s = if p.cancelled { "Stopped. ".to_string() } else { String::new() };
                            s += &format!(
                                "Thumbnails ready for {}",
                                plural(p.made, "photo or video", "photos and videos")
                            );
                            if p.failed > 0 {
                                s += &format!("; {} could not be read", p.failed);
                            }
                            s + "."
                        }
                        Err(e) => e,
                    });
                }
            }
        }
    }

    fn work(&self, ctx: &egui::Context, f: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }
}

/// Remove the oldest thumbnails beyond the chosen limit (quietly, a little after start-up).
pub fn trim_later(cache: PathBuf, limit_mb: u64) {
    if limit_mb == 0 {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(15));
        let _ = fv_app::thumbcache::trim(&cache, limit_mb);
    });
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let mut s = std::mem::take(&mut app.settings_scr);
    s.poll();
    page(ui, "settings", 960.0, |ui| {
        ui.label(RichText::new("Settings").font(bold(26.0)));
        ui.add_space(10.0);
        text_size(app, ui);
        ui.add_space(12.0);
        start_up(app, ui);
        ui.add_space(12.0);
        viewing(app, ui);
        ui.add_space(12.0);
        deleting(app, ui);
        ui.add_space(12.0);
        crate::defaults::card(app, &mut s.open_with, ui);
        ui.add_space(12.0);
        thumbs(app, &mut s, ui, &ctx);
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "Settings are saved automatically, in {} (inside the FancyViewer folder; nothing is written to the Mac's \
                 own folders).",
                app.data_root.join("settings").display()
            ))
            .color(colors::MUTED)
            .small(),
        );
    });
    questions(app, &mut s, ui);
    app.settings_scr = s;
}

fn viewing(app: &mut App, ui: &mut egui::Ui) {
    card(ui, |ui| {
        ui.label(RichText::new("Full-screen viewing").font(bold(18.0)));
        ui.label("How big a picture is shown when it opens:");
        let mut v = app.app_prefs.view_size;
        for (choice, text, note) in [
            (
                ViewSize::Fill,
                "Fill the screen",
                "The longer side touches the edge of the screen; small pictures are enlarged.",
            ),
            (
                ViewSize::ShrinkOnly,
                "Shrink large pictures only",
                "Big pictures are made smaller to fit; small ones stay at their real size.",
            ),
            (
                ViewSize::Real,
                "Real size (100 %)",
                "Pixel for pixel; big pictures go past the edges (drag to look around, 0 fits).",
            ),
        ] {
            ui.radio_value(&mut v, choice, text);
            ui.label(RichText::new(note).color(colors::MUTED).small());
        }
        if v != app.app_prefs.view_size {
            app.app_prefs.view_size = v;
            crate::settings::save(&app.data_root, "app", &app.app_prefs);
        }
    });
}

fn deleting(app: &mut App, ui: &mut egui::Ui) {
    card(ui, |ui| {
        ui.label(RichText::new("Deleting").font(bold(18.0)));
        let mut ask = app.app_prefs.ask_before_trash;
        if ui.checkbox(&mut ask, "Ask before moving pictures to the Trash").changed() {
            app.app_prefs.ask_before_trash = ask;
            crate::settings::save(&app.data_root, "app", &app.app_prefs);
        }
        ui.label(
            RichText::new(
                "The Delete key (⌫) moves the selected pictures, or the one on screen, to the Trash; Cmd+Z in the \
                 browser or Put Back in the Trash brings them back. Deleting permanently (Cmd+Option+⌫) always \
                 asks. In the Photos library, Photos itself asks.",
            )
            .color(colors::MUTED)
            .small(),
        );
    });
}

fn start_up(app: &mut App, ui: &mut egui::Ui) {
    card(ui, |ui| {
        ui.label(RichText::new("Starting").font(bold(18.0)));
        if ui.checkbox(&mut app.app_prefs.remember_folder, "Remember the last used folder").changed() {
            crate::settings::save(&app.data_root, "app", &app.app_prefs);
        }
        ui.label(
            RichText::new(
                "On: FancyViewer opens the folder you had open last time. Off: it starts with no folder open. \
                 The window's size and position, the width of the folder tree and the text size are always \
                 remembered.",
            )
            .color(colors::MUTED)
            .small(),
        );
    });
}

fn text_size(app: &mut App, ui: &mut egui::Ui) {
    card(ui, |ui| {
        ui.label(RichText::new("Text size").font(bold(18.0)));
        ui.horizontal(|ui| {
            for (k, (label, z)) in SIZES.iter().enumerate() {
                let on = (app.app_prefs.zoom - z).abs() < 0.01;
                let b = egui::Button::new(RichText::new(*label).size(13.0 + k as f32 * 2.5))
                    .fill(if on { colors::ACCENT.gamma_multiply(0.25) } else { colors::CELL })
                    .stroke(Stroke::new(1.0, if on { colors::ACCENT } else { colors::CELL_HOVER }));
                if ui.add(b).clicked() {
                    app.app_prefs.zoom = *z;
                    ui.ctx().set_zoom_factor(*z);
                    crate::settings::save(&app.data_root, "app", &app.app_prefs);
                }
            }
        });
        ui.label(
            RichText::new("Makes everything bigger, including buttons and pictures.").color(colors::MUTED).small(),
        );
    });
}

fn thumbs(app: &mut App, s: &mut SettingsScr, ui: &mut egui::Ui, ctx: &egui::Context) {
    let dir = app.loader_cache();
    if s.cache.is_none() && s.prescan.is_none() {
        s.cache = Some((0, 0)); // asked; the real numbers follow
        let d = dir.clone();
        s.work(ctx, move || {
            let (n, b) = fv_app::thumbcache::info(&d);
            Msg::Info(n, b)
        });
    }
    card(ui, |ui| {
        ui.label(RichText::new("Thumbnails").font(bold(18.0)));
        ui.label(
            RichText::new(
                "FancyViewer keeps small copies of your photos so folders open quickly. They are only copies — removing \
                 them never touches a photo.",
            )
            .color(colors::MUTED),
        );
        if let Some((n, b)) = s.cache {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} · {}", plural(n, "thumbnail", "thumbnails"), bytes(b))).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Show the folder").clicked() {
                        let _ = fv_platform::open_in_file_manager(&dir);
                    }
                });
            });
        }
        ui.label(RichText::new(dir.display().to_string()).monospace().small().color(colors::MUTED));
        ui.label(
            RichText::new(format!(
                "{}  Kept next to FancyViewer, so they travel with it (for example on a USB stick).",
                icons::CHECK
            ))
            .color(colors::GREEN)
            .small(),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Keep the cache under");
            let cur = app.app_prefs.cache_limit_mb;
            let label = LIMITS.iter().find(|l| l.0 == cur).map_or("2 GB", |l| l.1);
            let mut pick = None;
            egui::ComboBox::from_id_salt("cache-limit").selected_text(label).show_ui(ui, |ui| {
                for (v, t) in LIMITS {
                    if ui.selectable_label(cur == v, t).clicked() {
                        pick = Some(v);
                    }
                }
            });
            let busy = s.busy();
            if ui.add_enabled(!busy, egui::Button::new("Tidy up now")).clicked() || pick.is_some_and(|v| v > 0) {
                let (d, lim) = (dir.clone(), pick.unwrap_or(cur).max(1));
                s.work(ctx, move || {
                    let (n, b) = fv_app::thumbcache::trim(&d, if lim == 0 { u64::MAX / (1 << 21) } else { lim });
                    Msg::Removed(if n > 0 {
                        format!("{} removed ({}).", plural(n, "old thumbnail", "old thumbnails"), bytes(b))
                    } else {
                        "The cache is within the limit; nothing to remove.".into()
                    })
                });
            }
            if ui.add_enabled(!busy, egui::Button::new("Empty the cache…")).clicked() {
                s.ask = Some(Ask::Empty);
            }
            if let Some(v) = pick {
                app.app_prefs.cache_limit_mb = v;
                crate::settings::save(&app.data_root, "app", &app.app_prefs);
            }
        });
        ui.label(
            RichText::new(
                "When it grows past this, the thumbnails you have not looked at for the longest time are removed.",
            )
            .color(colors::MUTED)
            .small(),
        );
        ui.add_space(6.0);
        ui.label(RichText::new("Make thumbnails in advance").font(bold(15.0)));
        ui.label(
            RichText::new(
                "For a big photo collection: make all thumbnails now (for example overnight), so every folder opens \
                 instantly later.",
            )
            .color(colors::MUTED)
            .small(),
        );
        let busy = s.busy();
        ui.add_enabled_ui(!busy, |ui| {
            shell::folder_row(ui, "prescan-folder", &mut s.folder, "Which folder should get its thumbnails now?");
            ui.checkbox(&mut s.deep, "Include all sub-folders");
            ui.checkbox(&mut s.previews, "Also the large previews for full-screen viewing (uses more room)");
        });
        if let Some((d, t, n)) = &s.prescan {
            let f = if *t > 0 { *d as f32 / *t as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(f).animate(*t == 0).desired_height(10.0));
            let txt = if *t > 0 { format!("{d} of {t} · {n}") } else { n.clone() };
            ui.label(RichText::new(txt).color(colors::MUTED).small());
        }
        if let Some(n) = &s.note {
            ui.label(RichText::new(n).color(colors::GREEN).small());
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if shell::accent(ui, !busy && !s.folder.trim().is_empty(), "Make thumbnails now") {
                    s.note = None;
                    s.prescan = Some((0, 0, "Looking for photos…".into()));
                    s.cancel.store(false, Ordering::SeqCst);
                    let (tx, c, d, root, deep, cancel) = (
                        s.tx.clone(),
                        ctx.clone(),
                        dir.clone(),
                        PathBuf::from(s.folder.trim()),
                        s.deep,
                        s.cancel.clone(),
                    );
                    let sizes: Vec<u32> = if s.previews { vec![320, 640, 1280] } else { vec![320, 640] };
                    std::thread::spawn(move || {
                        let (tx2, c2) = (tx.clone(), c.clone());
                        let last = std::sync::Mutex::new(Instant::now() - Duration::from_secs(1));
                        let progress = move |dn: usize, t: usize, n: &str| {
                            if let Ok(mut l) = last.lock()
                                && (l.elapsed() > Duration::from_millis(80) || dn == t)
                            {
                                *l = Instant::now();
                                let _ = tx2.send(Msg::Progress(dn, t, n.to_string()));
                                c2.request_repaint();
                            }
                        };
                        let r = fv_app::thumbcache::prescan(&d, &root, deep, &sizes, &progress, &cancel);
                        let _ = tx.send(Msg::Prescanned(r));
                        c.request_repaint();
                    });
                }
                if busy && ui.button(format!("{}  Stop", icons::STOP)).clicked() {
                    s.cancel.store(true, Ordering::SeqCst);
                }
            });
        });
    });
}

fn questions(app: &mut App, s: &mut SettingsScr, ui: &mut egui::Ui) {
    let Some(a) = &s.ask else { return };
    let ctx = ui.ctx().clone();
    let (title, text, button) = match a {
        Ask::Empty => (
            "Empty the thumbnail cache?".to_string(),
            "Your photos are not touched; the thumbnails are made again when you look at a folder (that takes a moment \
             the first time)."
                .to_string(),
            "Remove them",
        ),
    };
    let mut yes = false;
    let mut no = false;
    egui::Modal::new(egui::Id::unique("settings-ask")).show(&ctx, |ui| {
        ui.set_width(480.0);
        ui.label(RichText::new(&title).font(bold(18.0)));
        ui.add_space(6.0);
        ui.label(&text);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let b =
                egui::Button::new(RichText::new(format!("  {button}  ")).color(Color32::WHITE)).fill(colors::ACCENT);
            yes = ui.add(b).clicked();
            no = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
        });
    });
    if no {
        s.ask = None;
        return;
    }
    if !yes {
        return;
    }
    match s.ask.take() {
        Some(Ask::Empty) => {
            let d = app.loader_cache();
            s.work(&ctx, move || {
                let (n, b) = fv_app::thumbcache::clear(&d);
                Msg::Removed(format!("{} removed ({}).", plural(n, "thumbnail", "thumbnails"), bytes(b)))
            });
        }
        None => {}
    }
}
