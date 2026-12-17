//! A 3D model in the full-screen viewer: loaded once on a worker thread, then drawn again for every new view
//! (drag to turn, zoom keys) on another worker, at the screen's size. While the mouse drags, a half-size
//! drawing keeps it quick; when it stops, a sharp one follows. Only the newest view is ever drawn.

use fv_image::model3d::{self, Model, View};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

pub struct Turner {
    pub path: PathBuf,
    loading: Option<Receiver<Result<Arc<Model>, String>>>,
    model: Option<Arc<Model>>,
    pub error: Option<String>,
    pub view: View,
    drawing: Option<Receiver<(View, [u32; 2], image::RgbaImage)>>,
    shown: Option<(View, [u32; 2])>,
    tex: Option<egui::TextureHandle>,
}

impl Turner {
    pub fn is_model(ext: &str) -> bool {
        model3d::EXTENSIONS.contains(&ext)
    }

    pub fn open(path: &Path, ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let (p, ctx2) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let r = match std::fs::metadata(&p) {
                Ok(m) if m.len() > model3d::MAX_FILE => Err(format!(
                    "This 3D file is too large to show ({} MB; FancyViewer shows files up to {} MB).",
                    m.len() >> 20,
                    model3d::MAX_FILE >> 20
                )),
                Ok(_) => std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| model3d::load(&b)).map(Arc::new),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(r);
            ctx2.request_repaint();
        });
        Turner {
            path: path.to_path_buf(),
            loading: Some(rx),
            model: None,
            error: None,
            view: View::default(),
            drawing: None,
            shown: None,
            tex: None,
        }
    }

    pub fn turn(&mut self, d: egui::Vec2) {
        self.view.yaw += d.x * 0.4;
        self.view.pitch = (self.view.pitch + d.y * 0.4).clamp(-89.0, 89.0);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.view.zoom = (self.view.zoom * factor).clamp(0.2, 20.0);
    }

    pub fn reset(&mut self) {
        self.view = View::default();
    }

    /// What to say about the model (size, triangles), once it is loaded.
    pub fn about(&self) -> Option<String> {
        let m = self.model.as_ref()?;
        let [x, y, z] = m.size();
        let objects = if m.objects > 1 { format!(" · {} objects", m.objects) } else { String::new() };
        Some(format!(
            "3D model · {} triangles · {x:.1} × {z:.1} × {y:.1} (width × depth × height){objects} · drag to turn, + − zoom, 0 resets",
            group(m.triangles())
        ))
    }

    /// The picture for this frame: `px` is the drawing area in pixels; `quick` while the user drags.
    pub fn frame(&mut self, ctx: &egui::Context, px: [u32; 2], quick: bool) -> Option<egui::TextureHandle> {
        if let Some(rx) = &self.loading
            && let Ok(r) = rx.try_recv()
        {
            self.loading = None;
            match r {
                Ok(m) => self.model = Some(m),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(rx) = &self.drawing
            && let Ok((view, size, img)) = rx.try_recv()
        {
            self.drawing = None;
            let s = [img.width() as usize, img.height() as usize];
            let ci = egui::ColorImage::from_rgba_unmultiplied(s, img.as_raw());
            let name = format!("{}#3d", self.path.display());
            match &mut self.tex {
                Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)),
            }
            self.shown = Some((view, size));
        }
        let model = self.model.clone()?;
        let size = if quick { [px[0] / 2, px[1] / 2] } else { px };
        let want = (self.view, size);
        if self.drawing.is_none() && self.shown != Some(want) && size[0] > 0 && size[1] > 0 {
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            let view = self.view;
            std::thread::spawn(move || {
                let img = model3d::render(&model, view, size[0], size[1]);
                let _ = tx.send((view, size, img));
                ctx2.request_repaint();
            });
            self.drawing = Some(rx);
        }
        self.tex.clone()
    }
}

/// 1234567 → "1 234 567".
fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_are_grouped() {
        assert_eq!(super::group(1_234_567), "1 234 567");
        assert_eq!(super::group(950), "950");
    }
}
