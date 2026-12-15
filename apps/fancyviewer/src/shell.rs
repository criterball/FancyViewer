//! The app around the screens: which screen is shown (the File browser, Settings, Help), the header on every
//! screen but the File browser (it has its own bar), the main buttons, the keys that work everywhere, and the
//! question before closing while a job still runs.
//!
//! Keys: Esc back to the File browser · Cmd+B browser · Cmd+, Settings · F1 Help · Cmd+Q quit.

use crate::{App, bold, colors, icons};
use egui::{Color32, Key, RichText};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Screen {
    #[default]
    Browse,
    Settings,
    Help,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Browse => "Browse files",
            Screen::Settings => "Settings",
            Screen::Help => "Help",
        }
    }
}

impl App {
    /// The thumbnail cache the loader uses (`cache` in the data folder).
    pub fn loader_cache(&self) -> std::path::PathBuf {
        self.data_root.join("cache")
    }

    /// Text and buttons one step bigger (+1) or smaller (−1), 80 % to 160 %; saved with the settings.
    pub fn change_zoom(&mut self, ctx: &egui::Context, step: i32) {
        let z = ((self.app_prefs.zoom * 10.0).round() + step as f32).clamp(8.0, 16.0) / 10.0;
        if (z - self.app_prefs.zoom).abs() > 0.001 {
            self.app_prefs.zoom = z;
            ctx.set_zoom_factor(z);
            crate::settings::save(&self.data_root, "app", &self.app_prefs);
        }
        self.note = Some((format!("Text size {} %", (z * 100.0).round()), std::time::Instant::now()));
    }

    pub fn go(&mut self, s: Screen) {
        if s != self.screen {
            self.screen = s;
            self.on_screen_shown(s);
        }
    }

    /// What is still running and would stop if the app closed now (None: nothing).
    pub fn running_work(&self) -> Option<String> {
        let job = self.job.is_some() || self.settings_scr.busy();
        job.then(|| {
            "A job is still running. If you quit now it stops part-way; files already finished stay as they are."
                .to_string()
        })
    }

    pub fn request_exit(&mut self, ctx: &egui::Context) {
        if self.running_work().is_some() {
            self.exit_ask = true;
        } else {
            self.exit_ok = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Keys that work on every screen (not while a dialog, the viewer or a text box has the keyboard).
    pub fn global_keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.exit_ask {
            return;
        }
        let p = |k: Key| ctx.input(|i| crate::pressed(i, k));
        let cmd = |k: Key| p(k).is_some_and(|m| m.command && !m.shift && !m.alt);
        let mut to = None;
        if ctx.text_edit_focused() {
        } else if cmd(Key::Equals) || cmd(Key::Plus) {
            self.change_zoom(ctx, 1);
        } else if cmd(Key::Minus) {
            self.change_zoom(ctx, -1);
        }
        if p(Key::F1).is_some() {
            to = Some(Screen::Help);
        } else if cmd(Key::B) {
            to = Some(Screen::Browse);
        } else if cmd(Key::Comma) {
            to = Some(Screen::Settings);
        } else if p(Key::Escape).is_some_and(|m| m.is_none())
            && self.screen != Screen::Browse
            && !ctx.text_edit_focused()
        {
            to = Some(Screen::Browse);
        }
        if cmd(Key::Q) {
            self.request_exit(ctx);
        }
        if let Some(s) = to {
            self.go(s);
        }
    }

    /// Keep the window's place and size, and the tree's width, for next time (saved when the window closes).
    pub fn remember_layout(&mut self, ctx: &egui::Context) {
        let (outer, inner, full) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.fullscreen.unwrap_or(false) || v.maximized.unwrap_or(false))
        });
        // The full-screen viewer is not a place to remember.
        if !full
            && self.viewer.is_none()
            && self.slideshow.is_none()
            && let (Some(o), Some(i)) = (outer, inner)
        {
            self.app_prefs.window = Some([o.min.x, o.min.y, i.width(), i.height()]);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            crate::settings::save(&self.data_root, "app", &self.app_prefs);
        }
    }

    /// Close requested by the window's own ✕ (or Alt+F4): ask first while something still runs.
    pub fn guard_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit_ok && self.running_work().is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.exit_ask = true;
        }
    }

    pub fn exit_question(&mut self, ctx: &egui::Context) {
        if !self.exit_ask {
            return;
        }
        let Some(msg) = self.running_work() else {
            self.exit_ask = false;
            return;
        };
        egui::Modal::new(egui::Id::unique("exit-ask")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new(format!("{}  Quit FancyViewer?", icons::WARNING)).font(bold(18.0)));
            ui.add_space(8.0);
            ui.label(msg);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let exit = egui::Button::new(RichText::new("  Quit anyway  ").color(Color32::WHITE)).fill(colors::RED);
                if ui.add(exit).clicked() {
                    self.exit_ask = false;
                    self.exit_ok = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button("Keep working").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.exit_ask = false;
                }
            });
        });
    }

    /// The right-hand main buttons (drawn right to left): Exit, Settings, Help, Tools and — on the other
    /// screens — Browse.
    pub fn nav_buttons(&mut self, ui: &mut egui::Ui) {
        let exit =
            egui::Button::new(RichText::new(format!(" {}  Quit ", icons::EXIT)).font(bold(16.0)).color(Color32::WHITE))
                .fill(colors::RED);
        if ui.add(exit).on_hover_text("Quit FancyViewer (Cmd+Q)").clicked() {
            self.request_exit(ui.ctx());
        }
        ui.add_space(6.0);
        let mut to = None;
        for (s, icon, label, tip) in [
            (Screen::Settings, icons::SETTINGS, "Settings", "Settings (Cmd+,)"),
            (Screen::Help, icons::HELP, "Help", "Help (F1)"),
            (Screen::Browse, icons::FOLDER, "Browse", "Browse files (Esc, Cmd+B)"),
        ] {
            if ui.selectable_label(self.screen == s, format!("{icon}  {label}")).on_hover_text(tip).clicked() {
                to = Some(s);
            }
        }
        if let Some(s) = to {
            self.go(s);
        }
    }

    /// The header of every screen except the File browser.
    pub fn header(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("screen-header").frame(egui::Frame::new().fill(colors::PANEL).inner_margin(8.0)).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let brand = egui::Button::new(
                        RichText::new(format!("{}  FancyViewer", icons::PICTURES)).font(bold(17.0)).color(colors::TEXT),
                    )
                    .frame(false);
                    if ui.add(brand).on_hover_text("Browse files (Esc)").clicked() {
                        self.go(Screen::Browse);
                    }
                    ui.separator();
                    ui.label(RichText::new(self.screen.title()).color(colors::MUTED).size(16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.nav_buttons(ui);
                        if self.running_work().is_some() {
                            ui.add_space(8.0);
                            ui.spinner();
                            ui.label(RichText::new("Working…").color(colors::AMBER));
                        }
                    });
                });
            },
        );
    }

    /// Draw the shown screen (everything but the File browser).
    pub fn screen_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.header(ui);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(colors::BG).inner_margin(0.0)).show(ui, |ui| {
            match self.screen {
                Screen::Browse => {}
                Screen::Settings => crate::settingscr::show(self, ui),
                Screen::Help => crate::help::show(self, ui),
            }
        });
        let _ = ctx;
    }

    fn on_screen_shown(&mut self, s: Screen) {
        if s == Screen::Settings {
            self.settings_scr.refresh()
        }
    }
}

/// A centred column for the screens' content, at most `max` points wide, scrolling when taller than the window.
pub fn page(ui: &mut egui::Ui, id: &str, max: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        let w = ui.available_width();
        let inner = max.min(w - 32.0).max(300.0);
        let side = ((w - inner) / 2.0).max(16.0);
        ui.horizontal_top(|ui| {
            ui.add_space(side);
            ui.allocate_ui_with_layout(egui::vec2(inner, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_max_width(inner);
                ui.set_min_width(inner);
                ui.add_space(24.0);
                add(ui);
                ui.add_space(32.0);
            });
        });
    });
}

/// A card: a rounded box in the panel colour.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(colors::PANEL)
        .stroke(egui::Stroke::new(1.0, colors::CELL_HOVER))
        .corner_radius(10.0)
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// "12.3 MB" etc. — 1024-based like Explorer and the File browser, so the numbers match.
pub fn bytes(n: u64) -> String {
    crate::browse::human_size(n)
}

/// Pick a folder (the system dialog). `start`: where it opens.
pub fn pick_folder(title: &str, start: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let mut d = rfd::FileDialog::new().set_title(title);
    if let Some(s) = start.filter(|s| s.is_dir()) {
        d = d.set_directory(s);
    }
    d.pick_folder()
}

/// A folder row: the path in a text box plus "Choose…".
pub fn folder_row(ui: &mut egui::Ui, id: &str, path: &mut String, title: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        // Room for the "Choose…" button (about 120 points) so the row never runs past the card.
        let w = (ui.available_width() - 136.0).max(120.0);
        changed |= ui.add(egui::TextEdit::singleline(path).id_salt(id).desired_width(w)).changed();
        if ui.button(format!("{}  Choose…", icons::FOLDER)).clicked() {
            let start = std::path::PathBuf::from(path.trim());
            if let Some(p) = pick_folder(title, Some(&start)) {
                *path = p.display().to_string();
                changed = true;
            }
        }
    });
    changed
}

/// An accent-coloured button that is not the screen's main one (Ctrl+Enter does not press it).
pub fn accent(ui: &mut egui::Ui, enabled: bool, text: &str) -> bool {
    let b = egui::Button::new(RichText::new(format!("  {text}  ")).font(bold(15.0)).color(Color32::WHITE))
        .fill(colors::ACCENT);
    ui.add_enabled(enabled, b).clicked()
}

/// "1 photo", "3 photos".
pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
