//! Writes a two-second test clip (a ball moving across) in every container FancyViewer reads:
//! `cargo run -p fv-video --example clips -- <folder>` gives clip.mkv, clip.avi, clip.ts, clip.m2ts.

use craft_media::{avi, matroska, mpegts};
use craft_video::h264::{Encoder, EncoderConfig, PacketFormat, YuvFrame};
use std::fs::File;

const W: u32 = 320;
const H: u32 = 240;
const FRAMES: i64 = 60;

/// The frame number `n` as Y'CbCr 4:2:0 planes.
fn picture(n: i64) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let cx = 30 + n as i32 * 4;
    let y = (0..W * H)
        .map(|i| {
            let (x, yy) = ((i % W) as i32, (i / W) as i32);
            if (x - cx).pow(2) + (yy - 120).pow(2) < 900 { 210 } else { 40 + (x / 4) as u8 }
        })
        .collect();
    let (cw, ch) = (W / 2, H / 2);
    let u = (0..cw * ch).map(|i| if ((i % cw) as i32 * 2 - cx).pow(2) + ((i / cw) as i32 * 2 - 120).pow(2) < 900 { 20 } else { 150 }).collect();
    let v = vec![130u8; (cw * ch) as usize];
    (y, u, v)
}

fn encode(format: PacketFormat) -> (Vec<craft_video::h264::Packet>, Vec<u8>) {
    let mut cfg = EncoderConfig::new(W, H, 30, 1);
    cfg.format = format;
    let mut enc = Encoder::new(cfg).unwrap();
    let mut out = Vec::new();
    for n in 0..FRAMES {
        let (y, u, v) = picture(n);
        let f = YuvFrame { y: &y, u: &u, v: &v, y_stride: W as usize, uv_stride: (W / 2) as usize };
        out.extend(enc.encode(&f, n).unwrap());
    }
    out.extend(enc.flush());
    (out, enc.avcc())
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let frame_ns = 1_000_000_000 / 30;

    // Matroska: length-prefixed NAL units, the parameter sets in CodecPrivate.
    let (packets, avcc) = encode(PacketFormat::LengthPrefixed);
    let mut spec = matroska::TrackSpec::new(matroska::TrackKind::Video, "V_MPEG4/ISO/AVC");
    spec.codec_private = avcc;
    spec.video_size = Some((W, H));
    let f = File::create(dir.join("clip.mkv")).unwrap();
    let mut mkv = matroska::MkvWriter::new(f, vec![spec], Default::default()).unwrap();
    for p in &packets {
        mkv.write_frame(0, p.pts * frame_ns, p.keyframe, &p.data, None).unwrap();
    }
    mkv.finish().unwrap();

    // AVI and MPEG transport streams: Annex B with the parameter sets in band.
    let (packets, _) = encode(PacketFormat::AnnexB);
    let f = File::create(dir.join("clip.avi")).unwrap();
    let spec = avi::StreamSpec::Video(avi::VideoSpec::new(*b"H264", W, H, 30, 1));
    let mut a = avi::AviWriter::new(f, vec![spec], Default::default()).unwrap();
    for p in &packets {
        a.write_chunk(0, &p.data, p.keyframe).unwrap();
    }
    a.finish().unwrap();

    for name in ["clip.ts", "clip.m2ts"] {
        let f = File::create(dir.join(name)).unwrap();
        let streams = [mpegts::mux::Stream::new(0x100, mpegts::mux::Codec::H264)];
        let mut m = mpegts::mux::Muxer::new(f, Default::default(), &streams).unwrap();
        for p in &packets {
            let (pts, dts) = (90_000 + p.pts * 3000, 90_000 + p.dts * 3000);
            let frame = mpegts::mux::Frame { data: &p.data, pts, dts: Some(dts), key: p.keyframe };
            m.write_frame(0, &frame).unwrap();
        }
        m.finish().unwrap();
    }
    println!("wrote clip.mkv, clip.avi, clip.ts, clip.m2ts");
}
