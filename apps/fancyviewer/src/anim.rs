//! Animated GIF, WebP and AVIF in the viewer: every frame is decoded on a worker thread, then the
//! frames are shown in turn with their own timing, looping. Space pauses, as with a video.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Longest side of a frame (as for still pictures in the viewer).
const MAX_SIDE: u32 = 4096;

/// The frames of an animation, empty for a still picture. An animated AVIF keeps its pictures in a
/// video track, so it is read like a video.
fn frames_of(bytes: &[u8], max_side: u32) -> Vec<fv_image::view::Frame> {
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" && &bytes[8..12] == b"avis" {
        let frames = fv_video::frames_bytes(bytes, max_side).unwrap_or_default();
        if frames.len() < 2 {
            return Vec::new();
        }
        return frames
            .into_iter()
            .map(|(img, delay_ms)| fv_image::view::Frame {
                image: image::DynamicImage::ImageRgb8(img).to_rgba8(),
                delay_ms,
            })
            .collect();
    }
    fv_image::view::decode_frames(bytes, max_side).unwrap_or_default()
}

pub struct Anim {
    pub path: PathBuf,
    rx: Option<Receiver<Vec<fv_image::view::Frame>>>,
    frames: Vec<(egui::TextureHandle, u32)>,
    /// When frame 0 of the current loop started (moved forward while paused).
    start: Instant,
    paused: Option<Instant>,
}

impl Anim {
    pub fn open(path: &Path, ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let (p, ctx2) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let frames = std::fs::read(&p).ok().map(|b| frames_of(&b, MAX_SIDE)).unwrap_or_default();
            let _ = tx.send(frames);
            ctx2.request_repaint();
        });
        Anim { path: path.to_path_buf(), rx: Some(rx), frames: Vec::new(), start: Instant::now(), paused: None }
    }

    /// Whether `ext` can hold an animation (checked before opening anything).
    pub fn may_move(ext: &str) -> bool {
        matches!(ext, "gif" | "webp" | "avif")
    }

    /// `true` once it is known to be an animation (more than one frame).
    pub fn moving(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn paused(&self) -> bool {
        self.paused.is_some()
    }

    pub fn toggle(&mut self) {
        match self.paused.take() {
            Some(at) => self.start += at.elapsed(),
            None => self.paused = Some(Instant::now()),
        }
    }

    /// Takes the decoded frames when they are ready and returns the frame to show now; asks for
    /// a repaint when the next one is due.
    pub fn frame(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if let Some(rx) = &self.rx
            && let Ok(frames) = rx.try_recv()
        {
            self.rx = None;
            let name = self.path.display().to_string();
            self.frames = frames
                .into_iter()
                .enumerate()
                .map(|(i, f)| {
                    let size = [f.image.width() as usize, f.image.height() as usize];
                    let img = egui::ColorImage::from_rgba_unmultiplied(size, f.image.as_raw());
                    (ctx.load_texture(format!("{name}#frame{i}"), img, egui::TextureOptions::LINEAR), f.delay_ms)
                })
                .collect();
            self.start = Instant::now();
        }
        if !self.moving() {
            return None;
        }
        let total: u64 = self.frames.iter().map(|f| u64::from(f.1)).sum::<u64>().max(1);
        let now = self.paused.unwrap_or_else(Instant::now);
        let mut t = now.duration_since(self.start).as_millis() as u64 % total;
        for (tex, ms) in &self.frames {
            let ms = u64::from(*ms);
            if t < ms {
                if self.paused.is_none() {
                    ctx.request_repaint_after(Duration::from_millis(ms - t));
                }
                return Some(tex.clone());
            }
            t -= ms;
        }
        self.frames.last().map(|f| f.0.clone())
    }
}
