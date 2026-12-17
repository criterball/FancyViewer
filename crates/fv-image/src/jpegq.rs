//! How a JPEG file was compressed: an estimate of its quality (1–100), whether its colour detail is halved
//! (chroma subsampling) and whether it is progressive — so an edit can be saved "the same as the original".
//!
//! JPEG files do not store a quality number. They store quantisation tables (how coarsely each detail level
//! is kept); most programs make them by scaling the example tables of the JPEG standard (Annex K) with a
//! quality factor. The estimate is the quality whose scaled luminance table is closest to the file's.
//! Cameras that use their own tables get the nearest equivalent.

/// What was found in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegSource {
    /// Estimated quality, 1–100.
    pub quality: u8,
    /// Colour detail is stored at lower resolution than brightness (4:2:0, 4:2:2 …).
    pub subsampled: bool,
    pub progressive: bool,
}

/// The JPEG standard's example luminance table (Annex K.1), in zig-zag order as files store it.
const STD_LUMA_ZIGZAG: [u16; 64] = [
    16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35, 37, 29, 40, 58, 51,
    61, 60, 57, 51, 56, 55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80, 109, 81, 87, 95, 98, 103, 104, 103, 62, 77,
    113, 121, 112, 100, 120, 92, 101, 103, 99,
];

/// The standard table scaled for `q` the usual way (factor 5000/q below 50, 200 − 2q above).
fn scaled(q: u32) -> [u16; 64] {
    let s = if q < 50 { 5000 / q } else { 200 - 2 * q };
    STD_LUMA_ZIGZAG.map(|v| ((u32::from(v) * s + 50) / 100).clamp(1, 255) as u16)
}

/// Read the tables and frame header of a JPEG file (only the header part is needed).
pub fn inspect(bytes: &[u8]) -> Option<JpegSource> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2;
    let mut luma: Option<[u16; 64]> = None;
    let mut frame: Option<(bool, bool)> = None; // (progressive, subsampled)
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            return None;
        }
        let m = bytes[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD9 || m == 0xDA {
            break; // end of image / start of the picture data: the header is over
        }
        let len = usize::from(u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]));
        let seg = bytes.get(i + 4..i + 2 + len)?;
        match m {
            // DQT: one or more tables (precision + id, then 64 values of 8 or 16 bits).
            0xDB => {
                let mut j = 0;
                while j < seg.len() {
                    let (precision, id) = (seg[j] >> 4, seg[j] & 15);
                    j += 1;
                    let size = if precision == 0 { 64 } else { 128 };
                    let t = seg.get(j..j + size)?;
                    if id == 0 {
                        let mut v = [0u16; 64];
                        for (k, x) in v.iter_mut().enumerate() {
                            *x = if precision == 0 { u16::from(t[k]) } else { u16::from_be_bytes([t[2 * k], t[2 * k + 1]]) };
                        }
                        luma = Some(v);
                    }
                    j += size;
                }
            }
            // SOF0 / SOF1 (sequential) and SOF2 (progressive): components with their sampling factors.
            0xC0..=0xC2 => {
                let n = usize::from(*seg.get(5)?);
                let samp: Vec<u8> = (0..n).filter_map(|c| seg.get(6 + 3 * c + 1).copied()).collect();
                let subsampled = n >= 3 && samp.iter().skip(1).any(|&s| s != samp[0]);
                frame = Some((m == 0xC2, subsampled));
            }
            _ => {}
        }
        i += 2 + len;
    }
    let luma = luma?;
    let (progressive, subsampled) = frame?;
    let err = |q: u32| -> u64 {
        scaled(q).iter().zip(&luma).map(|(a, b)| u64::from(a.abs_diff(*b))).sum()
    };
    let quality = (1..=100).min_by_key(|&q| err(q))? as u8;
    Some(JpegSource { quality, subsampled, progressive })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChannelLayout, Image, SampleType};

    fn photo() -> Image {
        let (w, h) = (96u32, 64u32);
        let d: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 2) as u8, (i / w * 3) as u8, ((i * 7) % 256) as u8]).collect();
        Image::from_raw(w, h, ChannelLayout::Rgb, SampleType::U8, d).unwrap()
    }

    /// Files written at a known quality are read back at (about) that quality, with their layout.
    #[test]
    fn quality_and_layout_are_found_again() {
        for (q, subsample, kind) in [
            (90u8, true, crate::JpegKind::Standard),
            (75, false, crate::JpegKind::Progressive),
            (50, true, crate::JpegKind::Standard),
            (97, false, crate::JpegKind::Optimised),
        ] {
            let d = tempfile::tempdir().unwrap();
            let p = d.path().join("x.jpg");
            let opts = crate::SaveOptions { quality: q, jpeg_subsample: subsample, jpeg_kind: kind };
            crate::save(&photo(), crate::Format::Jpeg, opts, &p).unwrap();
            let s = inspect(&std::fs::read(&p).unwrap()).unwrap();
            assert!(s.quality.abs_diff(q) <= 1, "{q}: found {}", s.quality);
            assert_eq!(s.subsampled, subsample, "{q}");
            assert_eq!(s.progressive, kind == crate::JpegKind::Progressive, "{q}");
        }
    }

    #[test]
    fn not_a_jpeg() {
        assert!(inspect(b"\x89PNG").is_none());
        assert!(inspect(&[0xFF, 0xD8, 0xFF]).is_none());
    }
}
