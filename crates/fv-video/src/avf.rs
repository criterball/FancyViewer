//! The Mac's own video engine for playback: AVFoundation reads the file and decodes on the graphics
//! chip (VideoToolbox), so big H.264 / HEVC / ProRes videos play smoothly. Used for the files it can
//! play (MP4, MOV, M4V, 3GP); everything else, and anything it refuses, goes through our own
//! decoders. `FANCYVIEWER_NO_AVF=1` turns it off.

use crate::play::{Frame, Sound};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAssetReader, AVAssetReaderOutput, AVAssetReaderStatus, AVAssetReaderTrackOutput, AVAssetTrack, AVMediaTypeAudio,
    AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_media::{CMSampleBuffer, CMVideoFormatDescriptionGetPresentationDimensions, CMTime, CMTimeRange, kCMTimePositiveInfinity};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;

/// `kCVPixelFormatType_32BGRA`.
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
/// `kAudioFormatLinearPCM`.
const LPCM: u32 = u32::from_be_bytes(*b"lpcm");
/// The sound is resampled to this rate by the engine.
const SOUND_RATE: u32 = 48_000;

pub fn enabled() -> bool {
    std::env::var_os("FANCYVIEWER_NO_AVF").is_none()
}

/// Containers the engine opens; asked before anything is loaded.
fn container_ok(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "mp4" | "m4v" | "mov" | "qt" | "3gp" | "3g2")
}

fn asset(path: &Path) -> Option<Retained<AVURLAsset>> {
    let s = NSString::from_str(path.to_str()?);
    let url = NSURL::fileURLWithPath(&s);
    Some(unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) })
}

#[allow(deprecated)] // the synchronous track list: we are on a worker thread already
fn track(asset: &AVURLAsset, video: bool) -> Option<Retained<AVAssetTrack>> {
    let kind = unsafe { if video { AVMediaTypeVideo } else { AVMediaTypeAudio } }?;
    let tracks = unsafe { asset.tracksWithMediaType(kind) };
    tracks.firstObject()
}

/// Whether the engine can decode the file's pictures.
pub fn can_play(path: &Path) -> bool {
    if !container_ok(path) {
        return false;
    }
    let Some(a) = asset(path) else { return false };
    track(&a, true).is_some_and(|t| unsafe { t.isPlayable() }) && reader(&a, true, 0.0).is_some()
}

/// Whether the engine can decode the file's sound.
pub fn has_sound(path: &Path) -> bool {
    if !container_ok(path) {
        return false;
    }
    let Some(a) = asset(path) else { return false };
    track(&a, false).is_some_and(|t| unsafe { t.isPlayable() }) && reader(&a, false, 0.0).is_some()
}

fn dict(pairs: &[(&NSString, Retained<AnyObject>)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<&NSString> = pairs.iter().map(|p| p.0).collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|p| &*p.1).collect();
    NSDictionary::from_slices(&keys, &values)
}

fn number(v: u32) -> Retained<AnyObject> {
    Retained::into_super(Retained::into_super(Retained::into_super(NSNumber::new_u32(v))))
}

fn flag(v: bool) -> Retained<AnyObject> {
    Retained::into_super(Retained::into_super(Retained::into_super(NSNumber::new_bool(v))))
}

/// A started reader of the video (BGRA pictures) or sound (stereo float samples) from `from` seconds.
fn reader(
    a: &AVURLAsset,
    video: bool,
    from: f64,
) -> Option<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)> {
    let t = track(a, video)?;
    let settings = if video {
        // The CoreVideo key is a CFString; CFString and NSString are the same object.
        let key: &NSString = unsafe { &*(kCVPixelBufferPixelFormatTypeKey as *const _ as *const NSString) };
        dict(&[(key, number(BGRA))])
    } else {
        let k = |s: &str| NSString::from_str(s);
        let (f, r, c, d, fl, ni, be) = (
            k("AVFormatIDKey"),
            k("AVSampleRateKey"),
            k("AVNumberOfChannelsKey"),
            k("AVLinearPCMBitDepthKey"),
            k("AVLinearPCMIsFloatKey"),
            k("AVLinearPCMIsNonInterleaved"),
            k("AVLinearPCMIsBigEndianKey"),
        );
        dict(&[
            (&f, number(LPCM)),
            (&r, number(SOUND_RATE)),
            (&c, number(2)),
            (&d, number(32)),
            (&fl, flag(true)),
            (&ni, flag(false)),
            (&be, flag(false)),
        ])
    };
    unsafe {
        let reader = AVAssetReader::assetReaderWithAsset_error(a).ok()?;
        let out = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&t, Some(&settings));
        out.setAlwaysCopiesSampleData(false);
        let base: &AVAssetReaderOutput = &out;
        if !reader.canAddOutput(base) {
            return None;
        }
        reader.addOutput(base);
        if from > 0.0 {
            reader.setTimeRange(CMTimeRange { start: CMTime::with_seconds(from, 600), duration: kCMTimePositiveInfinity });
        }
        if !reader.startReading() {
            return None;
        }
        Some((reader, out))
    }
}

/// Quarter turns clockwise from a track's display transform.
fn quarter_turns(t: &AVAssetTrack) -> u8 {
    let m = unsafe { t.preferredTransform() };
    match (m.a.round() as i32, m.b.round() as i32, m.c.round() as i32, m.d.round() as i32) {
        (0, 1, -1, 0) => 1,
        (-1, 0, 0, -1) => 2,
        (0, -1, 1, 0) => 3,
        _ => 0,
    }
}

fn seconds(t: CMTime) -> f64 {
    let s = unsafe { t.seconds() };
    if s.is_finite() { s } else { 0.0 }
}

/// The pictures from `from` seconds, RGBA, upright, at most `max_side`.
pub fn pictures(path: &Path, from: f64, max_side: u32, tx: &SyncSender<Frame>, stop: &AtomicBool) {
    let Some(a) = asset(path) else { return };
    let Some(t) = track(&a, true) else { return };
    let turns = quarter_turns(&t);
    let Some((reader, out)) = reader(&a, true, from) else { return };
    while !stop.load(Ordering::Relaxed) {
        let Some(sb) = (unsafe { out.copyNextSampleBuffer() }) else { break };
        let time = seconds(unsafe { sb.presentation_time_stamp() });
        if time + 0.001 < from {
            continue;
        }
        if let Some(f) = picture(&sb, max_side, turns, time)
            && tx.send(f).is_err()
        {
            break;
        }
    }
    finish(&reader);
}

/// Stop a reader that is still going; say why it stopped early when debugging.
fn finish(reader: &AVAssetReader) {
    let status = unsafe { reader.status() };
    if status == AVAssetReaderStatus::Reading {
        unsafe { reader.cancelReading() };
    } else if status == AVAssetReaderStatus::Failed && std::env::var_os("FV_VIDEO_DEBUG").is_some() {
        let why = unsafe { reader.error() }.map(|e| e.localizedDescription().to_string()).unwrap_or_default();
        eprintln!("video engine stopped: {why}");
    }
}

/// One BGRA pixel buffer as an upright RGBA frame (nearest sample per output pixel).
fn picture(sb: &CMSampleBuffer, max_side: u32, turns: u8, time: f64) -> Option<Frame> {
    // The shape it is shown at: pixels need not be square.
    let aspect = unsafe { sb.format_description() }.and_then(|d| {
        let s = unsafe { CMVideoFormatDescriptionGetPresentationDimensions(&d, true, false) };
        (s.width > 0.0 && s.height > 0.0).then(|| s.width / s.height)
    });
    let img = unsafe { sb.image_buffer() }?;
    // SAFETY: a pixel buffer from the sample buffer, unlocked again below.
    if unsafe { CVPixelBufferLockBaseAddress(&img, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let (w, h) = (CVPixelBufferGetWidth(&img), CVPixelBufferGetHeight(&img));
    let stride = CVPixelBufferGetBytesPerRow(&img);
    let base = CVPixelBufferGetBaseAddress(&img) as *const u8;
    let result = (|| {
        if base.is_null() || w == 0 || h == 0 || stride < w * 4 {
            return None;
        }
        // SAFETY: the buffer is locked and holds `h` rows of `stride` bytes.
        let src = unsafe { std::slice::from_raw_parts(base, stride * h) };
        let disp_w = aspect.map_or(w as f64, |a| (h as f64 * a).max(1.0));
        let scale = (f64::from(max_side.max(1)) / disp_w.max(h as f64)).min(1.0);
        let (ow, oh) = (((disp_w * scale).round() as usize).max(1), ((h as f64 * scale).round() as usize).max(1));
        let mut rgba = vec![0u8; ow * oh * 4];
        for oy in 0..oh {
            let y = ((oy as f64 + 0.5) * h as f64 / oh as f64) as usize;
            let row = &src[y.min(h - 1) * stride..];
            for ox in 0..ow {
                let x = ((ox as f64 + 0.5) * w as f64 / ow as f64) as usize;
                let p = &row[x.min(w - 1) * 4..][..4];
                rgba[(oy * ow + ox) * 4..][..4].copy_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        let (rgba, fw, fh) = turn(rgba, ow, oh, turns);
        Some(Frame { time, width: fw as u32, height: fh as u32, rgba })
    })();
    unsafe { CVPixelBufferUnlockBaseAddress(&img, CVPixelBufferLockFlags::ReadOnly) };
    result
}

/// Turn an RGBA picture by quarter turns clockwise.
fn turn(rgba: Vec<u8>, w: usize, h: usize, turns: u8) -> (Vec<u8>, usize, usize) {
    if turns == 0 {
        return (rgba, w, h);
    }
    let (nw, nh) = if turns == 2 { (w, h) } else { (h, w) };
    let mut out = vec![0u8; rgba.len()];
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = match turns {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            out[(ny * nw + nx) * 4..][..4].copy_from_slice(&rgba[(y * w + x) * 4..][..4]);
        }
    }
    (out, nw, nh)
}

/// The sound from `from` seconds, interleaved stereo `f32` at 48 kHz.
pub fn sound(path: &Path, from: f64, tx: &SyncSender<Sound>, stop: &AtomicBool) {
    let Some(a) = asset(path) else { return };
    let Some((reader, out)) = reader(&a, false, from) else { return };
    while !stop.load(Ordering::Relaxed) {
        let Some(sb) = (unsafe { out.copyNextSampleBuffer() }) else { break };
        let time = seconds(unsafe { sb.presentation_time_stamp() });
        let Some(block) = (unsafe { sb.data_buffer() }) else { continue };
        let len = unsafe { block.data_length() };
        if len < 8 {
            continue;
        }
        let mut stereo = vec![0f32; len / 4];
        let Some(dst) = std::ptr::NonNull::new(stereo.as_mut_ptr().cast()) else { continue };
        if unsafe { block.copy_data_bytes(0, stereo.len() * 4, dst) } != 0 {
            continue;
        }
        // Whole frames only.
        stereo.truncate(stereo.len() & !1);
        let skip = if time < from { ((((from - time) * f64::from(SOUND_RATE)) as usize) * 2).min(stereo.len()) } else { 0 };
        if skip >= stereo.len() {
            continue;
        }
        let time = time + (skip / 2) as f64 / f64::from(SOUND_RATE);
        if tx.send(Sound { time, rate: SOUND_RATE, stereo: stereo.split_off(skip) }).is_err() {
            break;
        }
    }
    finish(&reader);
}
