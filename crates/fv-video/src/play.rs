//! Playing a video (through the Mac's own engine when it can play the file, see `avf`): the pictures
//! and the sound decoded on worker threads, ahead of time, into
//! small queues the player takes from. Nothing here touches a screen or a speaker — the app shows the frames
//! and sends the sound to the audio device (the sound is the clock, like FilmCraft's player).
//!
//! Both streams start at a time (for seeking): the picture decoder starts at the key frame before it and
//! drops what comes earlier; the sound decoder starts at the packet that holds it and trims the rest.

use crate::demux::{Kind, Media};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};

use crate::{Error, err};
use craft_video::frame::{ColorFamily, Samples, VideoFrame};

/// What a video is, before playing it.
#[derive(Clone, Debug)]
pub struct VideoInfo {
    /// Upright picture size (phone videos turned).
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub has_audio: bool,
}

pub fn info(path: &Path) -> Result<VideoInfo, Error> {
    info_rust(path)
}

fn info_rust(path: &Path) -> Result<VideoInfo, Error> {
    let file = std::fs::File::open(path).map_err(|x| err("cannot open", x))?;
    let m = Media::open(&file)?;
    let t = m.video.as_ref().ok_or_else(|| Error("no video in this file".into()))?;
    let (mut w, mut h) = (t.width, t.height);
    if w == 0 || h == 0 {
        // MPEG streams keep the size inside the picture data: decode the first picture for it.
        let img = crate::poster(path, u32::MAX)?;
        (w, h) = img.dimensions();
    } else if matches!(t.rotation, Some(1 | 3)) {
        (w, h) = (h, w);
    }
    Ok(VideoInfo { width: w, height: h, duration: t.duration, has_audio: m.audio.is_some() })
}

/// One decoded picture, ready to show: RGBA, upright, at most the requested size.
pub struct Frame {
    /// Presentation time in seconds from the start.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Sound, interleaved stereo `f32` at the track's own rate.
pub struct Sound {
    pub time: f64,
    pub rate: u32,
    pub stereo: Vec<f32>,
}

/// A stream of decoded items from a worker thread; dropping it stops the thread.
pub struct Stream<T> {
    rx: Receiver<T>,
    stop: Arc<AtomicBool>,
    ended: bool,
}

impl<T> Stream<T> {
    /// The next item if one is ready (never waits).
    pub fn try_next(&mut self) -> Option<T> {
        match self.rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.ended = true;
                None
            }
        }
    }

    /// The thread finished (the end of the file, or an error) and everything was taken.
    pub fn ended(&self) -> bool {
        self.ended
    }
}

impl<T> Drop for Stream<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn spawn<T: Send + 'static>(
    depth: usize,
    work: impl FnOnce(&SyncSender<T>, &AtomicBool) + Send + 'static,
) -> Stream<T> {
    let (tx, rx) = sync_channel(depth);
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    std::thread::Builder::new()
        .name("video-decode".into())
        .spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&tx, &s2)));
        })
        .expect("start a decoder thread");
    Stream { rx, stop, ended: false }
}

/// Use Windows' own video engine (graphics card) when it can play the file; `FANCYVIEWER_NO_MF=1` turns it off.
#[cfg_attr(not(windows), allow(dead_code))]
fn use_mf() -> bool {
    cfg!(windows) && std::env::var_os("FANCYVIEWER_NO_MF").is_none()
}

/// The pictures from `from` seconds on, at most `max_side` pixels on the longest side.
pub fn pictures(path: &Path, from: f64, max_side: u32) -> Stream<Frame> {
    #[cfg(windows)]
    if use_mf() && crate::mf::can_play(path) {
        let p = path.to_path_buf();
        return spawn(4, move |tx, stop| crate::mf::pictures(&p, from, max_side, tx, stop));
    }
    #[cfg(target_os = "macos")]
    if crate::avf::enabled() && crate::avf::can_play(path) {
        let p = path.to_path_buf();
        return spawn(4, move |tx, stop| crate::avf::pictures(&p, from, max_side, tx, stop));
    }
    pictures_rust(path, from, max_side)
}

fn pictures_rust(path: &Path, from: f64, max_side: u32) -> Stream<Frame> {
    let path: PathBuf = path.to_path_buf();
    spawn(4, move |tx, stop| {
        let Ok(file) = std::fs::File::open(&path) else { return };
        let Ok(media) = Media::open(&file) else { return };
        let Some(track) = media.video.as_ref() else { return };
        let start = track.key_before(track.packet_at(from));
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
        let Ok(mut dec) = crate::TrackDecoder::with_threads(&track.params, threads) else { return };
        let send = |f: VideoFrame| -> bool {
            let t = f.pts.map_or(0.0, |p| track.secs(p));
            if t + 0.001 < from {
                return true; // before the seek point: decoded, not shown
            }
            match to_rgba(&f, max_side, track.rotation) {
                Some((w, h, rgba)) => tx.send(Frame { time: t, width: w, height: h, rgba }).is_ok(),
                None => true,
            }
        };
        for (i, s) in track.packets.iter().enumerate().skip(start) {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(packet) = media.read(&file, Kind::Video, i) else { continue };
            for f in dec.decode(&packet, s.pts).unwrap_or_default() {
                if !send(f) {
                    return;
                }
            }
        }
        for f in dec.flush().unwrap_or_default() {
            if !send(f) {
                return;
            }
        }
    })
}

/// The sound from `from` seconds on (none when the file has no sound or its codec is not supported).
pub fn sound(path: &Path, from: f64) -> Option<Stream<Sound>> {
    #[cfg(windows)]
    if use_mf() && crate::mf::has_sound(path) {
        let p = path.to_path_buf();
        return Some(spawn(16, move |tx, stop| crate::mf::sound(&p, from, tx, stop)));
    }
    #[cfg(target_os = "macos")]
    if crate::avf::enabled() && crate::avf::has_sound(path) {
        let p = path.to_path_buf();
        return Some(spawn(16, move |tx, stop| crate::avf::sound(&p, from, tx, stop)));
    }
    sound_rust(path, from)
}

/// Our sound decoders: craft-audio's, and ADPCM from old camera AVI clips.
enum SoundDecoder {
    Craft(Box<craft_audio::TrackDecoder>),
    Adpcm(crate::adpcm::Decoder),
}

impl SoundDecoder {
    fn new(t: &crate::demux::Track, first: &[&[u8]]) -> Result<SoundDecoder, String> {
        if let Some((tag @ (2 | 0x11), block)) = t.wave {
            let p = &t.params;
            return crate::adpcm::Decoder::new(
                tag,
                p.channels.unwrap_or(1),
                p.sample_rate.unwrap_or(0),
                block,
                &p.extradata,
            )
            .map(SoundDecoder::Adpcm);
        }
        craft_audio::TrackDecoder::new(&t.params, first).map(|d| SoundDecoder::Craft(Box::new(d))).map_err(|e| e.to_string())
    }

    fn preroll(&self) -> usize {
        match self {
            SoundDecoder::Craft(d) => d.preroll(),
            SoundDecoder::Adpcm(_) => 0,
        }
    }

    /// The sample rate and the samples of each channel.
    fn decode(&mut self, packet: &[u8]) -> Result<(u32, Vec<Vec<f32>>), String> {
        match self {
            SoundDecoder::Craft(d) => d.decode(packet).map(|b| (b.sample_rate, b.channels)).map_err(|e| e.to_string()),
            SoundDecoder::Adpcm(d) => Ok((d.rate(), d.decode(packet))),
        }
    }
}

fn sound_rust(path: &Path, from: f64) -> Option<Stream<Sound>> {
    let path: PathBuf = path.to_path_buf();
    let first_packets = |media: &Media, file: &std::fs::File| -> Vec<Vec<u8>> {
        let n = media.audio.as_ref().map_or(0, |t| t.packets.len());
        (0..n.min(craft_audio::LOOKAHEAD_PACKETS)).filter_map(|i| media.read(file, Kind::Audio, i).ok()).collect()
    };
    // Check first that there is a sound track we can decode, so the caller knows whether to use a clock.
    {
        let file = std::fs::File::open(&path).ok()?;
        let media = Media::open(&file).ok()?;
        let debug = std::env::var_os("FV_VIDEO_DEBUG").is_some();
        let Some(t) = media.audio.as_ref() else {
            if debug {
                eprintln!("{}: no sound track found", path.display());
            }
            return None;
        };
        let first = first_packets(&media, &file);
        let refs: Vec<&[u8]> = first.iter().map(Vec::as_slice).collect();
        if let Err(e) = SoundDecoder::new(t, &refs) {
            if debug {
                eprintln!("{}: sound {:?} not played: {e}", path.display(), t.params.codec);
            }
            return None;
        }
    }
    Some(spawn(16, move |tx, stop| {
        let Ok(file) = std::fs::File::open(&path) else { return };
        let Ok(media) = Media::open(&file) else { return };
        let Some(track) = media.audio.as_ref() else { return };
        let first = first_packets(&media, &file);
        let refs: Vec<&[u8]> = first.iter().map(Vec::as_slice).collect();
        let Ok(mut dec) = SoundDecoder::new(track, &refs) else { return };
        // Start a little early (decoders need a packet or two to settle), then trim to `from`.
        let start = track.packet_at(from).saturating_sub(dec.preroll().max(2));
        for i in start..track.packets.len() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(packet) = media.read(&file, Kind::Audio, i) else { continue };
            let Ok((rate, channels)) = dec.decode(&packet) else { continue };
            let rate = rate.max(1);
            let n = channels.first().map_or(0, Vec::len);
            if n == 0 {
                continue;
            }
            let t = track.secs(track.packets[i].pts);
            // Skip what lies before the seek point.
            let skip = if t < from { (((from - t) * f64::from(rate)) as usize).min(n) } else { 0 };
            if skip >= n {
                continue;
            }
            let (l, r) = match channels.len() {
                1 => (&channels[0], &channels[0]),
                _ => (&channels[0], &channels[1]),
            };
            let mut stereo = Vec::with_capacity((n - skip) * 2);
            for k in skip..n {
                stereo.push(l[k]);
                stereo.push(r[k]);
            }
            let time = t + skip as f64 / f64::from(rate);
            if tx.send(Sound { time, rate, stereo }).is_err() {
                return;
            }
        }
    }))
}

/// A decoded frame as upright RGBA no bigger than `max_side` (nearest sample per output pixel), in parallel.
fn to_rgba(f: &VideoFrame, max_side: u32, rotation: Option<u8>) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = (f.width(), f.height());
    let planes = f.planes();
    if w == 0 || h == 0 || planes.is_empty() {
        return None;
    }
    let (sn, sd) = f.sar.filter(|&(n, d)| n > 0 && d > 0).unwrap_or((1, 1));
    let disp_w = (u64::from(w) * u64::from(sn) / u64::from(sd)).max(1) as f64;
    let scale = (f64::from(max_side.max(1)) / disp_w.max(f64::from(h))).min(1.0);
    let ow = ((disp_w * scale).round() as u32).max(1);
    let oh = ((f64::from(h) * scale).round() as u32).max(1);
    let family = f.family();
    if family != ColorFamily::Gray && planes.len() < 3 {
        return None;
    }
    let sub = f.subsampling();
    let (kr, kb) = crate::matrix(f.color.matrix, h);
    let full = f.color.full_range;
    // Fixed-point coefficients (×1024) for speed.
    let cr_r = (2.0 * (1.0 - kr) * 1024.0) as i32;
    let cb_b = (2.0 * (1.0 - kb) * 1024.0) as i32;
    let kg = 1.0 - kr - kb;
    let cr_g = (2.0 * (1.0 - kr) * kr / kg * 1024.0) as i32;
    let cb_g = (2.0 * (1.0 - kb) * kb / kg * 1024.0) as i32;
    let value = |p: &craft_video::frame::Plane, x: u32, y: u32| -> i32 {
        let i = y as usize * p.stride() + x as usize;
        match p.samples() {
            Samples::U8(v) => i32::from(v.get(i).copied().unwrap_or(0)),
            Samples::U16(v) => i32::from(v.get(i).copied().unwrap_or(0)) >> (p.bit_depth().clamp(8, 16) - 8),
        }
    };
    let xs: Vec<u32> =
        (0..ow).map(|ox| (((f64::from(ox) + 0.5) * f64::from(w) / f64::from(ow)) as u32).min(w - 1)).collect();
    let mut out = vec![255u8; (ow * oh * 4) as usize];
    out.par_chunks_mut((ow * 4) as usize).enumerate().for_each(|(oy, row)| {
        let y = (((oy as f64 + 0.5) * f64::from(h) / f64::from(oh)) as u32).min(h - 1);
        for (ox, &x) in xs.iter().enumerate() {
            let px = match family {
                ColorFamily::Gray => {
                    let v = value(&planes[0], x, y).clamp(0, 255) as u8;
                    [v, v, v]
                }
                ColorFamily::Rgb => [0, 1, 2].map(|i| value(&planes[i], x, y).clamp(0, 255) as u8),
                ColorFamily::YCbCr => {
                    let cx = (x >> sub.x).min(planes[1].width().saturating_sub(1));
                    let cy = (y >> sub.y).min(planes[1].height().saturating_sub(1));
                    let (mut yy, mut cb, mut cr) =
                        (value(&planes[0], x, y), value(&planes[1], cx, cy) - 128, value(&planes[2], cx, cy) - 128);
                    if !full {
                        yy = (yy - 16) * 1192 / 1024; // 255/219
                        cb = cb * 1166 / 1024; // 255/224
                        cr = cr * 1166 / 1024;
                    }
                    let r = yy + ((cr_r * cr) >> 10);
                    let g = yy - ((cb_g * cb + cr_g * cr) >> 10);
                    let b = yy + ((cb_b * cb) >> 10);
                    [r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8]
                }
            };
            row[ox * 4..ox * 4 + 3].copy_from_slice(&px);
        }
    });
    let img = image::RgbaImage::from_raw(ow, oh, out)?;
    let img = match rotation {
        Some(1) => image::imageops::rotate90(&img),
        Some(2) => image::imageops::rotate180(&img),
        Some(3) => image::imageops::rotate270(&img),
        _ => img,
    };
    let (w, h) = img.dimensions();
    Some((w, h, img.into_raw()))
}
