//! Round trips through craft-video's MPEG-4 encoder: our decoder must rebuild the picture the
//! encoder says a decoder reconstructs (to within the IDCT tolerance).

use super::*;
use craft_video::mpeg4::{Encoder, EncoderConfig, RateControl, YuvFrame};

/// A moving test picture: gradients, a sliding bar and a little texture.
fn scene(w: usize, h: usize, t: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut y = vec![0u8; w * h];
    for j in 0..h {
        for i in 0..w {
            let bar = if (i + 3 * t) % 48 < 12 { 90 } else { 0 };
            let tex = (i * 7 + j * 13 + t) % 17;
            y[j * w + i] = ((i * 160 / w) + (j * 60 / h) + bar + tex).min(255) as u8;
        }
    }
    let (cw, ch) = (w / 2, h / 2);
    let mut u = vec![0u8; cw * ch];
    let mut v = vec![0u8; cw * ch];
    for j in 0..ch {
        for i in 0..cw {
            u[j * cw + i] = (60 + (i + t) * 120 / cw) as u8;
            v[j * cw + i] = (200 - j * 100 / ch) as u8;
        }
    }
    (y, u, v)
}

fn close(a: &[u8], b: &[u8]) -> (u32, f64) {
    let max = a.iter().zip(b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs()).max().unwrap_or(0);
    let mean = a.iter().zip(b).map(|(x, y)| f64::from((i32::from(*x) - i32::from(*y)).abs())).sum::<f64>() / a.len() as f64;
    (max, mean)
}

fn round_trip(w: u32, h: u32, frames: usize, quant: u8, in_band: bool) {
    let mut cfg = EncoderConfig::new(w, h, 25, 1);
    cfg.rate = RateControl::Quant(quant);
    cfg.keyint = 10;
    cfg.headers_in_band = in_band;
    let mut enc = Encoder::new(cfg).unwrap();
    let mut dec = Decoder::new(if in_band { &[] } else { enc.extradata() }).unwrap();
    let mut recons = Vec::new();
    let mut got = Vec::new();
    for t in 0..frames {
        let (y, u, v) = scene(w as usize, h as usize, t);
        let p = enc
            .encode(&YuvFrame { y: &y, u: &u, v: &v, y_stride: w as usize, uv_stride: w as usize / 2 })
            .unwrap();
        recons.push(enc.reconstruction().unwrap());
        got.extend(dec.decode(&p.data, p.pts).unwrap());
    }
    got.extend(dec.flush().unwrap());
    assert_eq!(got.len(), frames, "one picture per packet");
    for (k, (f, r)) in got.iter().zip(&recons).enumerate() {
        assert_eq!(f.pts, Some(k as i64));
        let Samples::U8(y) = f.planes()[0].samples() else { panic!() };
        let Samples::U8(u) = f.planes()[1].samples() else { panic!() };
        let (max, mean) = close(y, &r.y);
        assert!(max <= 3 && mean < 0.2, "frame {k} luma: max {max}, mean {mean}");
        let (max, mean) = close(u, &r.u);
        assert!(max <= 3 && mean < 0.2, "frame {k} chroma: max {max}, mean {mean}");
    }
}

#[test]
fn simple_profile_round_trip() {
    round_trip(176, 144, 24, 4, true);
}

#[test]
fn headers_out_of_band_and_odd_sizes() {
    round_trip(130, 74, 12, 9, false);
}

#[test]
fn rubbish_is_an_error_not_a_panic() {
    let mut d = Decoder::new(&[]).unwrap();
    assert!(d.decode(&[0, 0, 1, 0xB6, 0xFF, 0x13, 0x37], 0).is_err());
    for seed in 0..200u32 {
        let junk: Vec<u8> = (0..300u32).map(|i| (i.wrapping_mul(2654435761).wrapping_add(seed * 77) >> 13) as u8).collect();
        let mut pkt = vec![0, 0, 1, 0x20];
        pkt.extend_from_slice(&junk);
        pkt.extend_from_slice(&[0, 0, 1, 0xB6]);
        pkt.extend_from_slice(&junk);
        let _ = d.decode(&pkt, 0);
    }
}
