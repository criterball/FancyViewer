//! The video object layer (VOL) and video object plane (VOP) headers of ISO/IEC 14496-2 §6.2.

use super::bits::Bits;
use super::tables::{DEFAULT_INTER_MATRIX, DEFAULT_INTRA_MATRIX, ZIGZAG};

pub type Res<T> = Result<T, String>;

#[derive(Clone, Debug)]
pub struct Vol {
    pub width: u32,
    pub height: u32,
    pub time_resolution: u32,
    /// Bits of `vop_time_increment`.
    pub time_bits: u32,
    pub interlaced: bool,
    /// 0 none, 1 static sprite, 2 global motion compensation.
    pub sprite: u8,
    pub warp_points: u32,
    pub warp_accuracy: u32,
    pub quant_bits: u32,
    /// First inverse quantisation method (MPEG matrices).
    pub mpeg_quant: bool,
    pub intra_matrix: [u8; 64],
    pub inter_matrix: [u8; 64],
    pub quarter_sample: bool,
    pub resync_disabled: bool,
    pub data_partitioned: bool,
    pub newpred: bool,
    pub reduced_resolution: bool,
    pub par: Option<(u32, u32)>,
}

const PAR_TABLE: [(u32, u32); 6] = [(0, 0), (1, 1), (12, 11), (10, 11), (16, 11), (40, 33)];

/// A quantisation matrix as sent: up to 64 values in zigzag order, a 0 repeating the last one.
fn read_matrix(b: &mut Bits) -> [u8; 64] {
    let mut m = [0u8; 64];
    let mut last = 0u8;
    let mut i = 0;
    while i < 64 {
        let v = b.read(8) as u8;
        if v == 0 {
            break;
        }
        last = v;
        m[ZIGZAG[i] as usize] = v;
        i += 1;
    }
    for k in i..64 {
        m[ZIGZAG[k] as usize] = last;
    }
    m
}

impl Vol {
    /// Parse the VOL header that starts after its start code (`00 00 01 2x`).
    pub fn parse(b: &mut Bits) -> Res<Vol> {
        b.skip(1); // random_accessible_vol
        b.skip(8); // video_object_type_indication
        let mut verid = 1;
        if b.bit() {
            verid = b.read(4);
            b.skip(3); // priority
        }
        let par = match b.read(4) {
            15 => {
                let (w, h) = (b.read(8), b.read(8));
                (w > 0 && h > 0).then_some((w, h))
            }
            i @ 1..=5 => Some(PAR_TABLE[i as usize]),
            _ => None,
        };
        if b.bit() {
            // vol_control_parameters
            let chroma = b.read(2);
            if chroma != 1 {
                return Err("only 4:2:0 MPEG-4 video is supported".into());
            }
            b.skip(1); // low_delay
            if b.bit() {
                // vbv_parameters: 15 + 1 + 15 + 1 + 15 + 1 + 3 + 11 + 1 + 15 + 1
                b.skip(79);
            }
        }
        let shape = b.read(2);
        if shape != 0 {
            return Err("MPEG-4 video with shaped (non-rectangular) objects is not supported".into());
        }
        b.skip(1);
        let time_resolution = b.read(16);
        if time_resolution == 0 {
            return Err("bad MPEG-4 time resolution".into());
        }
        b.skip(1);
        let time_bits = (32 - (time_resolution - 1).leading_zeros()).max(1);
        if b.bit() {
            // fixed_vop_time_increment. Some early encoders wrote it with another length: take the
            // length after which the size fields and their marker bits line up.
            let fits = |l: u32| {
                let mut t = b.clone();
                t.skip(l);
                // marker, width, marker, height, marker
                t.bit() && t.read(13) > 0 && t.bit() && t.read(13) > 0 && t.bit()
            };
            let len = std::iter::once(time_bits).chain(1..=16).find(|&l| fits(l)).unwrap_or(time_bits);
            b.skip(len);
        }
        b.skip(1);
        let width = b.read(13);
        b.skip(1);
        let height = b.read(13);
        b.skip(1);
        let interlaced = b.bit();
        b.skip(1); // obmc_disable
        let sprite = if verid == 1 { b.read(1) as u8 } else { b.read(2) as u8 };
        let (mut warp_points, mut warp_accuracy) = (0, 0);
        if sprite == 1 || sprite == 2 {
            if sprite != 2 {
                // static sprite size and position
                b.skip(13 + 1 + 13 + 1 + 13 + 1 + 13 + 1);
            }
            warp_points = b.read(6);
            warp_accuracy = b.read(2);
            if b.bit() {
                return Err("MPEG-4 sprites with brightness change are not supported".into());
            }
            if sprite != 2 {
                b.skip(1); // low_latency_sprite_enable
            }
        }
        let mut quant_bits = 5;
        if b.bit() {
            // not_8_bit
            quant_bits = b.read(4);
            let bpp = b.read(4);
            if bpp != 8 {
                return Err("only 8-bit MPEG-4 video is supported".into());
            }
        }
        let mpeg_quant = b.bit();
        let (mut intra_matrix, mut inter_matrix) = (DEFAULT_INTRA_MATRIX, DEFAULT_INTER_MATRIX);
        if mpeg_quant {
            if b.bit() {
                intra_matrix = read_matrix(b);
            }
            if b.bit() {
                inter_matrix = read_matrix(b);
            }
        }
        let quarter_sample = verid != 1 && b.bit();
        if !b.bit() {
            // complexity_estimation_disable = 0: an estimation header we do not need, but must skip.
            skip_complexity_header(b)?;
        }
        let resync_disabled = b.bit();
        let data_partitioned = b.bit();
        if data_partitioned {
            b.skip(1); // reversible_vlc
        }
        let (mut newpred, mut reduced_resolution) = (false, false);
        if verid != 1 {
            newpred = b.bit();
            if newpred {
                b.skip(3);
            }
            reduced_resolution = b.bit();
        }
        if b.bit() {
            // Scalability. Some early encoders set the flag with an empty description (sampling
            // factors of 0): that is no scalability at all.
            b.skip(1 + 4 + 1);
            let factors = [b.read(5), b.read(5), b.read(5), b.read(5)];
            if factors.iter().all(|&f| f != 0) {
                return Err("scalable MPEG-4 video is not supported".into());
            }
        }
        if width == 0 || height == 0 {
            return Err("bad MPEG-4 picture size".into());
        }
        Ok(Vol {
            width,
            height,
            time_resolution,
            time_bits,
            interlaced,
            sprite,
            warp_points,
            warp_accuracy,
            quant_bits,
            mpeg_quant,
            intra_matrix,
            inter_matrix,
            quarter_sample,
            resync_disabled,
            data_partitioned,
            newpred,
            reduced_resolution,
            par,
        })
    }
}

/// The complexity estimation header: which counts each VOP will carry. We note nothing; the VOP
/// header has the matching fields, which this decoder refuses (they are almost never written).
fn skip_complexity_header(_b: &mut Bits) -> Res<()> {
    Err("MPEG-4 video with complexity estimation is not supported".into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VopType {
    I,
    P,
    B,
    /// Sprite (GMC) VOP.
    S,
}

#[derive(Clone, Debug)]
pub struct Vop {
    pub kind: VopType,
    /// Whole seconds since the previous reference VOP (`modulo_time_base`).
    pub modulo: u32,
    pub increment: u32,
    pub coded: bool,
    pub rounding: u8,
    pub intra_dc_thr: u32,
    pub quant: u32,
    pub fcode_f: u32,
    pub fcode_b: u32,
    /// Global motion of an S-VOP, one point: (du, dv) in 1/(2 << accuracy) pixels.
    pub warp: [(i32, i32); 4],
    pub top_field_first: bool,
    pub alternate_scan: bool,
}

impl Vop {
    /// `skip_mid_marker`: DivX 5.0.0 build 413 leaves out the marker between the two coordinates of
    /// each warping point.
    pub fn parse(b: &mut Bits, vol: &Vol, skip_mid_marker: bool) -> Res<Vop> {
        let kind = match b.read(2) {
            0 => VopType::I,
            1 => VopType::P,
            2 => VopType::B,
            _ => VopType::S,
        };
        let mut modulo = 0;
        while b.bit() {
            modulo += 1;
            if modulo > 3600 || b.overrun {
                return Err("bad MPEG-4 time code".into());
            }
        }
        b.skip(1);
        let increment = b.read(vol.time_bits);
        b.skip(1);
        let coded = b.bit();
        let mut v = Vop {
            kind,
            modulo,
            increment,
            coded,
            rounding: 0,
            intra_dc_thr: 0,
            quant: 1,
            fcode_f: 1,
            fcode_b: 1,
            warp: [(0, 0); 4],
            top_field_first: false,
            alternate_scan: false,
        };
        if !coded {
            return Ok(v);
        }
        if vol.newpred {
            return Err("MPEG-4 video with NEWPRED is not supported".into());
        }
        if kind == VopType::P || (kind == VopType::S && vol.sprite == 2) {
            v.rounding = b.read(1) as u8;
        }
        if vol.reduced_resolution && matches!(kind, VopType::P | VopType::I) && b.bit() {
            return Err("reduced-resolution MPEG-4 video is not supported".into());
        }
        v.intra_dc_thr = b.read(3);
        if vol.interlaced {
            v.top_field_first = b.bit();
            v.alternate_scan = b.bit();
        }
        if kind == VopType::S && (vol.sprite == 1 || vol.sprite == 2) {
            for p in 0..vol.warp_points.min(4) as usize {
                let du = read_trajectory(b);
                if !skip_mid_marker {
                    b.skip(1);
                }
                let dv = read_trajectory(b);
                b.skip(1);
                v.warp[p] = (du, dv);
            }
            if vol.warp_points > 4 {
                return Err("MPEG-4 sprites with more than 4 points are not supported".into());
            }
            if vol.sprite == 1 {
                return Err("MPEG-4 static sprites are not supported".into());
            }
        }
        v.quant = b.read(vol.quant_bits).max(1);
        if kind != VopType::I {
            v.fcode_f = b.read(3).max(1);
        }
        if kind == VopType::B {
            v.fcode_b = b.read(3).max(1);
        }
        Ok(v)
    }
}

pub fn skip_trajectory(b: &mut Bits) {
    let _ = read_trajectory(b);
}

/// One `warping_mv_code` of the sprite trajectory (Table B-33 length code, then the value).
fn read_trajectory(b: &mut Bits) -> i32 {
    // dmv_length: 00 → 0, 010 → 1, 011 → 2, 100 → 3, 101 → 4, 110 → 5, 1110 → 6, 11110 → 7 … up to 14.
    let len = if b.peek(2) == 0 {
        b.skip(2);
        0
    } else if b.peek(3) < 7 {
        let c = b.read(3);
        c - 1
    } else {
        b.skip(3);
        let mut l = 6;
        while b.bit() && l < 14 {
            l += 1;
        }
        l
    };
    if len == 0 {
        return 0;
    }
    let code = b.read(len) as i32;
    if code >> (len - 1) == 0 { code - (1 << len) + 1 } else { code }
}
