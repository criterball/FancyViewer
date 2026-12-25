//! ADPCM sound as old digital cameras wrote it into AVI clips: the IMA kind (format tag 0x11) and the
//! MS kind (format tag 2). Both store fixed-size blocks; each block starts with the decoder's state,
//! then 4-bit codes, so every block decodes on its own.
#![allow(clippy::chunks_exact_to_as_chunks)] // the plain form reads more clearly here

/// Step sizes of the IMA coder (index 0..=88).
const IMA_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
/// How the IMA step index moves after each code (by its low three bits).
const IMA_INDEX: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
/// How the MS coder's step changes after each code (×1/256).
const MS_ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
/// The MS coder's standard predictor pairs (×1/256), used when the file carries none.
const MS_COEFS: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ima,
    Ms,
}

pub struct Decoder {
    kind: Kind,
    channels: usize,
    rate: u32,
    block: usize,
    coefs: Vec<(i32, i32)>,
}

impl Decoder {
    /// A decoder for the wave format `tag` (2 or 0x11) with `block` bytes per block.
    pub fn new(tag: u16, channels: u16, rate: u32, block: u16, extra: &[u8]) -> Result<Decoder, String> {
        let kind = match tag {
            0x11 => Kind::Ima,
            2 => Kind::Ms,
            _ => return Err(format!("not ADPCM (format {tag:#x})")),
        };
        let channels = usize::from(channels);
        let block = usize::from(block);
        if !(1..=2).contains(&channels) || rate == 0 {
            return Err("ADPCM: unusual channel count or rate".into());
        }
        let header = if kind == Kind::Ima { 4 } else { 7 } * channels;
        if block <= header {
            return Err("ADPCM: block too small".into());
        }
        let mut coefs = MS_COEFS.to_vec();
        if kind == Kind::Ms && extra.len() >= 4 {
            let n = usize::from(u16::from_le_bytes([extra[2], extra[3]]));
            let pairs: Vec<(i32, i32)> = extra[4..]
                .chunks_exact(4)
                .take(n)
                .map(|c| (i32::from(i16::from_le_bytes([c[0], c[1]])), i32::from(i16::from_le_bytes([c[2], c[3]]))))
                .collect();
            if pairs.len() == n && n > 0 {
                coefs = pairs;
            }
        }
        Ok(Decoder { kind, channels, rate, block, coefs })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Decode a packet (one or more whole blocks; a short last block is decoded as far as it goes).
    pub fn decode(&self, packet: &[u8]) -> Vec<Vec<f32>> {
        let mut out = vec![Vec::new(); self.channels];
        for b in packet.chunks(self.block) {
            match self.kind {
                Kind::Ima => self.ima_block(b, &mut out),
                Kind::Ms => self.ms_block(b, &mut out),
            }
        }
        out
    }

    fn ima_block(&self, b: &[u8], out: &mut [Vec<f32>]) {
        let ch = self.channels;
        if b.len() < 4 * ch {
            return;
        }
        let mut state: Vec<(i32, i32)> = (0..ch)
            .map(|c| {
                let h = &b[4 * c..];
                (i32::from(i16::from_le_bytes([h[0], h[1]])), i32::from(h[2]).min(88))
            })
            .collect();
        for (c, s) in state.iter().enumerate() {
            out[c].push(s.0 as f32 / 32768.0);
        }
        // Then 4 bytes (8 codes, low nibble first) for each channel in turn.
        for group in b[4 * ch..].chunks_exact(4 * ch) {
            for (c, bytes) in group.chunks_exact(4).enumerate() {
                let s = &mut state[c];
                for &byte in bytes {
                    for code in [byte & 15, byte >> 4] {
                        let v = ima_step(s, code);
                        out[c].push(v as f32 / 32768.0);
                    }
                }
            }
        }
    }

    fn ms_block(&self, b: &[u8], out: &mut [Vec<f32>]) {
        let ch = self.channels;
        if b.len() < 7 * ch {
            return;
        }
        let word = |i: usize| i32::from(i16::from_le_bytes([b[i], b[i + 1]]));
        // Predictor numbers, then steps, then the two most recent samples of each channel.
        let mut st: Vec<[i32; 5]> = (0..ch)
            .map(|c| {
                let (c1, c2) = self.coefs[usize::from(b[c]).min(self.coefs.len() - 1)];
                [c1, c2, word(ch + 2 * c), word(3 * ch + 2 * c), word(5 * ch + 2 * c)]
            })
            .collect();
        for (c, s) in st.iter().enumerate() {
            out[c].push(s[4] as f32 / 32768.0);
        }
        for (c, s) in st.iter().enumerate() {
            out[c].push(s[3] as f32 / 32768.0);
        }
        // Codes high nibble first, the channels taking turns.
        let mut c = 0;
        for &byte in &b[7 * ch..] {
            for code in [byte >> 4, byte & 15] {
                let s = &mut st[c];
                let [c1, c2, delta, s1, s2] = *s;
                let signed = if code >= 8 { i32::from(code) - 16 } else { i32::from(code) };
                let v = (((s1 * c1 + s2 * c2) >> 8) + signed * delta).clamp(-32768, 32767);
                s[4] = s1;
                s[3] = v;
                s[2] = ((MS_ADAPT[usize::from(code)] * delta) >> 8).clamp(16, 1 << 20); // capped: damaged blocks
                out[c].push(v as f32 / 32768.0);
                c = (c + 1) % ch;
            }
        }
    }
}

/// One IMA code applied to (sample, step index).
fn ima_step(s: &mut (i32, i32), code: u8) -> i32 {
    let step = IMA_STEPS[s.1 as usize];
    let mut diff = step >> 3;
    if code & 1 != 0 {
        diff += step >> 2;
    }
    if code & 2 != 0 {
        diff += step >> 1;
    }
    if code & 4 != 0 {
        diff += step;
    }
    s.0 = if code & 8 != 0 { s.0 - diff } else { s.0 + diff }.clamp(-32768, 32767);
    s.1 = (s.1 + IMA_INDEX[usize::from(code & 7)]).clamp(0, 88);
    s.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain IMA encoder (the same state machine, choosing the nearest code) for round trips.
    /// Returns the bytes and what a decoder must rebuild from them.
    fn ima_encode(samples: &[i16], block: usize) -> (Vec<u8>, Vec<i32>) {
        let per = (block - 4) * 2 + 1;
        let mut out = Vec::new();
        let mut rebuilt = Vec::new();
        let mut s = (0i32, 0i32);
        for chunk in samples.chunks(per) {
            s.0 = i32::from(chunk[0]);
            rebuilt.push(s.0);
            out.extend_from_slice(&chunk[0].to_le_bytes());
            out.extend_from_slice(&[s.1 as u8, 0]);
            let mut nibbles = Vec::new();
            for &x in &chunk[1..] {
                let best = (0..16u8)
                    .min_by_key(|&c| {
                        let mut t = s;
                        (ima_step(&mut t, c) - i32::from(x)).abs()
                    })
                    .unwrap();
                rebuilt.push(ima_step(&mut s, best));
                nibbles.push(best);
            }
            nibbles.resize(per - 1, 0);
            out.extend(nibbles.chunks(2).map(|p| p[0] | p[1] << 4));
        }
        (out, rebuilt)
    }

    #[test]
    fn ima_round_trip() {
        let wave: Vec<i16> = (0..505 * 4).map(|i| ((i as f64 * 0.05).sin() * 12000.0) as i16).collect();
        let (bytes, rebuilt) = ima_encode(&wave, 256);
        let d = Decoder::new(0x11, 1, 8000, 256, &[]).unwrap();
        let got = d.decode(&bytes);
        assert_eq!(got[0].len(), wave.len());
        let got: Vec<i32> = got[0].iter().map(|v| (v * 32768.0).round() as i32).collect();
        assert_eq!(got, rebuilt);
        // And it follows the wave once the step has grown (the first block starts at the smallest step).
        let worst = wave[505..].iter().zip(&got[505..]).map(|(a, b)| (i32::from(*a) - b).abs()).max().unwrap();
        assert!(worst < 1500, "{worst}");
    }

    #[test]
    fn ms_block_header_and_silence() {
        // One mono block: predictor 0, step 16, samples 100 then 200 (stored newest first), zero codes.
        let mut b = vec![0u8];
        b.extend_from_slice(&16i16.to_le_bytes());
        b.extend_from_slice(&200i16.to_le_bytes());
        b.extend_from_slice(&100i16.to_le_bytes());
        b.extend_from_slice(&[0; 8]);
        let d = Decoder::new(2, 1, 8000, b.len() as u16, &[]).unwrap();
        let got = d.decode(&b);
        assert_eq!(got[0].len(), 2 + 16);
        assert_eq!((got[0][0] * 32768.0) as i32, 100);
        assert_eq!((got[0][1] * 32768.0) as i32, 200);
        // Predictor (256, 0) holds the last value when every code is 0.
        assert!(got[0][2..].iter().all(|v| (v * 32768.0).round() as i32 == 200));
    }

    #[test]
    fn rubbish_does_not_panic() {
        for tag in [2, 0x11] {
            for ch in [1, 2] {
                let d = Decoder::new(tag, ch, 8000, 64, &[1, 2, 3]).unwrap();
                for n in 0..200 {
                    let junk: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8).collect();
                    d.decode(&junk);
                }
            }
        }
    }

    /// The chunks of a RIFF WAVE file: (format chunk, data chunk).
    fn wav(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let (mut fmt, mut data, mut i) = (Vec::new(), Vec::new(), 12);
        while i + 8 <= bytes.len() {
            let n = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
            let body = bytes[i + 8..(i + 8 + n).min(bytes.len())].to_vec();
            match &bytes[i..i + 4] {
                b"fmt " => fmt = body,
                b"data" => data = body,
                _ => {}
            }
            i += 8 + n + (n & 1);
        }
        (fmt, data)
    }

    /// Against a reference decode of a real file (made with any other ADPCM decoder):
    /// `FV_ADPCM_WAV=<adpcm.wav> FV_ADPCM_REF=<16-bit pcm.wav> cargo test -p fv-video adpcm_file -- --ignored`.
    #[test]
    #[ignore]
    fn adpcm_file() {
        let (Some(a), Some(b)) = (std::env::var_os("FV_ADPCM_WAV"), std::env::var_os("FV_ADPCM_REF")) else { return };
        let (fmt, data) = wav(&std::fs::read(a).unwrap());
        let le = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
        let extra = if fmt.len() > 18 { &fmt[18..] } else { &[][..] };
        let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
        let d = Decoder::new(le(0), le(2), rate, le(12), extra).unwrap();
        let got = d.decode(&data);
        let (_, pcm) = wav(&std::fs::read(b).unwrap());
        let want: Vec<i32> = pcm.chunks_exact(2).map(|c| i32::from(i16::from_le_bytes([c[0], c[1]]))).collect();
        let ch = got.len();
        let n = want.len() / ch;
        let mut worst = 0;
        for k in 0..n.min(got[0].len()) {
            for c in 0..ch {
                worst = worst.max(((got[c][k] * 32768.0).round() as i32 - want[k * ch + c]).abs());
            }
        }
        eprintln!("{} of {n} samples, worst difference {worst}", got[0].len());
        assert!(got[0].len() >= n && worst <= 1, "worst {worst}");
    }
}
