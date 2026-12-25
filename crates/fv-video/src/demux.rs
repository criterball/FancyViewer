//! One view of a video file whatever its container: MP4 / MOV, Matroska / WebM, AVI, and MPEG
//! transport and program streams (camcorder MTS / M2TS, DVD VOB, MPG). Each gives its first
//! video and sound track as a table of packets (time, size, key frame) and reads a packet on
//! demand. All demuxers are craft-media's (clean-room, every size from the file is bounded).

use crate::{Error, err};
use craft_media::{ByteSource, CodecParams, avi, isobmff, matroska, mpegts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Packet {
    /// Presentation time in ticks of the track.
    pub pts: i64,
    pub size: u32,
    pub key: bool,
}

pub(crate) struct Track {
    /// Index of the track / stream in its container.
    index: usize,
    pub params: CodecParams,
    /// Seconds per tick.
    pub tick: f64,
    /// Ticks to take off a packet time so the video starts at 0.
    pub offset: i64,
    pub packets: Vec<Packet>,
    /// Picture size as stored, and the turn to show it upright (quarter turns clockwise).
    pub width: u32,
    pub height: u32,
    pub rotation: Option<u8>,
    /// Length in seconds.
    pub duration: f64,
    /// AVI sound: the wave format tag and block size (ADPCM needs them).
    pub wave: Option<(u16, u16)>,
}

impl Track {
    /// Seconds from the start of the video for a packet time.
    pub fn secs(&self, pts: i64) -> f64 {
        ((pts - self.offset) as f64 * self.tick).max(0.0)
    }

    /// The last packet (in file order) shown at or before `t` seconds.
    pub fn packet_at(&self, t: f64) -> usize {
        let target = (t / self.tick) as i64 + self.offset;
        self.packets.iter().rposition(|p| p.pts <= target).unwrap_or(0)
    }

    /// The key frame at or before packet `i` (decoding has to start there).
    pub fn key_before(&self, i: usize) -> usize {
        (0..=i.min(self.packets.len().saturating_sub(1))).rev().find(|&k| self.packets[k].key).unwrap_or(0)
    }
}

enum Inner {
    Mp4(Box<isobmff::Mp4File>),
    Mkv(Box<matroska::MkvFile>),
    Avi(Box<avi::AviFile>),
    Ts(Box<mpegts::File>),
}

pub(crate) struct Media {
    inner: Inner,
    pub video: Option<Track>,
    pub audio: Option<Track>,
}

impl Media {
    pub fn open<S: ByteSource + ?Sized>(file: &S) -> Result<Media, Error> {
        // Enough for a transport stream's sync bytes to repeat a few times.
        let mut buf = [0u8; 4096];
        let n = (file.len().min(4096)) as usize;
        let head = if file.read_at(0, &mut buf[..n]).is_ok() { &buf[..n] } else { &buf[..0] };
        if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"AVI " {
            let a = avi::open(file).map_err(|x| err("not a readable AVI", x))?;
            return Ok(from_avi(a));
        }
        if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
            let m = matroska::open(file).map_err(|x| err("not a readable MKV / WebM", x))?;
            return Ok(from_mkv(m));
        }
        if mpegts::sniff(head).is_some() {
            let t = mpegts::open(file).map_err(|x| err("not a readable MPEG stream", x))?;
            return Ok(from_ts(t));
        }
        let m = isobmff::open(file).map_err(|x| err("not a readable video", x))?;
        Ok(from_mp4(m))
    }

    pub fn track(&self, kind: Kind) -> Option<&Track> {
        match kind {
            Kind::Video => self.video.as_ref(),
            Kind::Audio => self.audio.as_ref(),
        }
    }

    /// The data of packet `i` of the video or sound track.
    pub fn read<S: ByteSource + ?Sized>(&self, file: &S, kind: Kind, i: usize) -> Result<Vec<u8>, Error> {
        let t = self.track(kind).ok_or_else(|| Error("no such track".into()))?;
        let r = match &self.inner {
            Inner::Mp4(m) => m.read_sample(file, t.index, i).map_err(|x| x.to_string()),
            Inner::Mkv(m) => m.read_sample(file, t.index, i).map_err(|x| x.to_string()),
            Inner::Avi(a) => a.read_chunk(file, t.index, i).map_err(|x| x.to_string()),
            Inner::Ts(s) => s.read_unit(file, t.index, i).map_err(|x| x.to_string()),
        };
        r.map_err(|x| Error(format!("cannot read the video: {x}")))
    }
}

fn from_mp4(m: isobmff::Mp4File) -> Media {
    let track = |kind| {
        // An animated picture (animated AVIF) keeps its frames in a "pict" track (its transparency in an
        // "auxv" one, not read).
        let i = m.track_of_kind(kind).or_else(|| {
            (kind == isobmff::TrackKind::Video).then(|| m.tracks.iter().position(|t| &t.handler.0 == b"pict")).flatten()
        })?;
        let t = &m.tracks[i];
        Some(Track {
            index: i,
            params: t.codec_params(),
            tick: 1.0 / f64::from(t.timescale.max(1)),
            offset: t.edit_offset,
            packets: t.samples.iter().map(|s| Packet { pts: s.pts, size: s.size, key: s.is_sync }).collect(),
            width: t.width,
            height: t.height,
            rotation: t.display_rotation(),
            duration: t.duration as f64 / f64::from(t.timescale.max(1)),
            wave: None,
        })
    };
    let (video, audio) = (track(isobmff::TrackKind::Video), track(isobmff::TrackKind::Audio));
    Media { inner: Inner::Mp4(Box::new(m)), video, audio }
}

fn from_mkv(m: matroska::MkvFile) -> Media {
    let track = |kind| {
        let i = m.track_of_kind(kind)?;
        let t = &m.tracks[i];
        let (num, den) = t.timebase;
        let tick = num as f64 / den.max(1) as f64;
        let packets: Vec<Packet> =
            t.samples.iter().map(|s| Packet { pts: s.pts, size: s.size, key: s.keyframe }).collect();
        let first = packets.iter().map(|p| p.pts).min().unwrap_or(0);
        let last = t.samples.iter().map(|s| s.pts.saturating_add(s.duration as i64)).max().unwrap_or(0);
        let (w, h) = t.video.as_ref().map_or((0, 0), |v| (v.pixel_width, v.pixel_height));
        Some(Track {
            index: i,
            params: t.codec_params(),
            tick,
            offset: first.min(0),
            packets,
            width: w,
            height: h,
            rotation: None,
            duration: (last - first.min(0)) as f64 * tick,
            wave: None,
        })
    };
    let (video, audio) = (track(matroska::TrackKind::Video), track(matroska::TrackKind::Audio));
    Media { inner: Inner::Mkv(Box::new(m)), video, audio }
}

fn from_avi(a: avi::AviFile) -> Media {
    let track = |kind: avi::StreamKind| {
        let i = a.streams.iter().position(|s| s.kind == kind && !s.chunks.is_empty())?;
        let s = &a.streams[i];
        // Time base `scale / rate` seconds per unit. Video: one frame per chunk. Sound: fixed-size
        // samples counted in bytes, else (compressed, e.g. MP3) one frame per chunk.
        let tick = f64::from(s.scale.max(1)) / f64::from(s.rate.max(1));
        let mut at = i64::from(s.start);
        let packets: Vec<Packet> = s
            .chunks
            .iter()
            .map(|c| {
                let p = Packet { pts: at, size: c.size, key: c.key || !s.keyframes_known && at == 0 };
                at += if kind == avi::StreamKind::Audio && s.sample_size > 0 {
                    i64::from(c.size / s.sample_size)
                } else {
                    1
                };
                p
            })
            .collect();
        let (w, h) = s.video.as_ref().map_or((a.header.width, a.header.height), |b| {
            (b.width.unsigned_abs(), b.height.unsigned_abs())
        });
        Some(Track {
            index: i,
            params: s.codec_params(),
            tick,
            offset: 0,
            width: w,
            height: h,
            rotation: None,
            duration: at as f64 * tick,
            packets,
            wave: s.audio.as_ref().map(|w| (w.format_tag, w.block_align)),
        })
    };
    let (video, audio) = (track(avi::StreamKind::Video), track(avi::StreamKind::Audio));
    Media { inner: Inner::Avi(Box::new(a)), video, audio }
}

fn from_ts(f: mpegts::File) -> Media {
    // Both tracks count from the earliest time of either, so picture and sound stay together.
    let start = f
        .streams
        .iter()
        .filter(|s| matches!(s.kind(), mpegts::Kind::Video | mpegts::Kind::Audio))
        .filter_map(|s| s.pts_range().map(|r| r.0))
        .min()
        .unwrap_or(0);
    let track = |kind| {
        let i = f.streams.iter().position(|s| s.kind() == kind && !s.units.is_empty())?;
        let s = &f.streams[i];
        let mut last = start;
        let packets: Vec<Packet> = s
            .units
            .iter()
            .map(|u| {
                // A unit without its own time stamp follows the one before.
                let pts = u.pts.or(u.dts).unwrap_or(last);
                last = pts;
                Packet { pts, size: u.size, key: u.key }
            })
            .collect();
        let end = s.pts_range().map_or(start, |r| r.1);
        Some(Track {
            index: i,
            params: s.codec_params(),
            tick: 1.0 / 90_000.0,
            offset: start,
            packets,
            width: 0,
            height: 0,
            rotation: None,
            duration: (end - start) as f64 / 90_000.0,
            wave: None,
        })
    };
    let (video, audio) = (track(mpegts::Kind::Video), track(mpegts::Kind::Audio));
    Media { inner: Inner::Ts(Box::new(f)), video, audio }
}
