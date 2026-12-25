//! Variable-length code tables of ISO/IEC 14496-2 Annex B as `(code, length)` pairs, the code in
//! the low `length` bits. The tables are craft-video's MPEG-4 encoder's (craft-libs, MIT OR
//! Apache-2.0), written out from the standard; the decoding side (lookup tables, escapes) is ours.

/// Table B-6, `mcbpc` of an I-VOP macroblock, indexed by `(mb_type - 3) * 4 + cbpc`.
pub const MCBPC_INTRA: [(u16, u8); 8] = [(1, 1), (1, 3), (2, 3), (3, 3), (1, 4), (1, 6), (2, 6), (3, 6)];

/// Table B-7, `mcbpc` of a P-VOP macroblock, indexed by `mb_type * 4 + cbpc`
/// (`mb_type` 0 inter, 1 inter+q, 2 inter4v, 3 intra, 4 intra+q).
pub const MCBPC_INTER: [(u16, u8); 20] = [
    (1, 1),
    (3, 4),
    (2, 4),
    (5, 6),
    (3, 3),
    (7, 7),
    (6, 7),
    (5, 9),
    (2, 3),
    (5, 7),
    (4, 7),
    (5, 8),
    (3, 5),
    (4, 8),
    (3, 8),
    (3, 7),
    (4, 6),
    (4, 9),
    (3, 9),
    (2, 9),
];

/// Table B-8, `cbpy` indexed by the coded block pattern of an intra macroblock (block 0 in the
/// most significant of the four bits). An inter macroblock sends the code of the inverted pattern.
pub const CBPY: [(u16, u8); 16] =
    [(3, 4), (5, 5), (4, 5), (9, 4), (3, 5), (7, 4), (2, 6), (11, 4), (2, 5), (3, 6), (5, 4), (10, 4), (4, 4), (8, 4), (6, 4), (3, 2)];

/// Table B-12, `motion_code` by magnitude 0–32; a sign bit (1 = negative) follows every code but 0.
pub const MVD: [(u16, u8); 33] = [
    (1, 1),
    (1, 2),
    (1, 3),
    (1, 4),
    (3, 6),
    (5, 7),
    (4, 7),
    (3, 7),
    (11, 9),
    (10, 9),
    (9, 9),
    (17, 10),
    (16, 10),
    (15, 10),
    (14, 10),
    (13, 10),
    (12, 10),
    (11, 10),
    (10, 10),
    (9, 10),
    (8, 10),
    (7, 10),
    (6, 10),
    (5, 10),
    (4, 10),
    (7, 11),
    (6, 11),
    (5, 11),
    (4, 11),
    (3, 11),
    (2, 11),
    (3, 12),
    (2, 12),
];

/// Table B-13, `dct_dc_size_luminance` 0–12.
pub const DC_SIZE_LUMA: [(u16, u8); 13] =
    [(3, 3), (3, 2), (2, 2), (2, 3), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7), (1, 8), (1, 9), (1, 10), (1, 11)];

/// Table B-14, `dct_dc_size_chrominance` 0–12.
pub const DC_SIZE_CHROMA: [(u16, u8); 13] =
    [(3, 2), (2, 2), (1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7), (1, 8), (1, 9), (1, 10), (1, 11), (1, 12)];

/// The TCOEF escape code (`0000 011`), shared by both coefficient tables.
pub const ESCAPE: (u16, u8) = (3, 7);

/// Table B-16, intra TCOEF codes, ordered by `last`, then `run`, then `level` (as
/// [`INTRA_LMAX`] lays them out).
pub const INTRA_VLC: [(u16, u8); 102] = [
    // last 0, run 0, levels 1–27
    (0x2, 2),
    (0x6, 3),
    (0xF, 4),
    (0xD, 5),
    (0xC, 5),
    (0x15, 6),
    (0x13, 6),
    (0x12, 6),
    (0x17, 7),
    (0x1F, 8),
    (0x1E, 8),
    (0x1D, 8),
    (0x25, 9),
    (0x24, 9),
    (0x23, 9),
    (0x21, 9),
    (0x21, 10),
    (0x20, 10),
    (0xF, 10),
    (0xE, 10),
    (0x7, 11),
    (0x6, 11),
    (0x20, 11),
    (0x21, 11),
    (0x50, 12),
    (0x51, 12),
    (0x52, 12),
    // last 0, run 1, levels 1–10
    (0xE, 4),
    (0x14, 6),
    (0x16, 7),
    (0x1C, 8),
    (0x20, 9),
    (0x1F, 9),
    (0xD, 10),
    (0x22, 11),
    (0x53, 12),
    (0x55, 12),
    // last 0, run 2, levels 1–5
    (0xB, 5),
    (0x15, 7),
    (0x1E, 9),
    (0xC, 10),
    (0x56, 12),
    // last 0, run 3, levels 1–4
    (0x11, 6),
    (0x1B, 8),
    (0x1D, 9),
    (0xB, 10),
    // last 0, runs 4–7, levels 1–3
    (0x10, 6),
    (0x22, 9),
    (0xA, 10),
    (0xD, 6),
    (0x1C, 9),
    (0x8, 10),
    (0x12, 7),
    (0x1B, 9),
    (0x54, 12),
    (0x14, 7),
    (0x1A, 9),
    (0x57, 12),
    // last 0, runs 8–9, levels 1–2
    (0x19, 8),
    (0x9, 10),
    (0x18, 8),
    (0x23, 11),
    // last 0, runs 10–14, level 1
    (0x17, 8),
    (0x19, 9),
    (0x18, 9),
    (0x7, 10),
    (0x58, 12),
    // last 1, run 0, levels 1–8
    (0x7, 4),
    (0xC, 6),
    (0x16, 8),
    (0x17, 9),
    (0x6, 10),
    (0x5, 11),
    (0x4, 11),
    (0x59, 12),
    // last 1, run 1, levels 1–3
    (0xF, 6),
    (0x16, 9),
    (0x5, 10),
    // last 1, runs 2–6, levels 1–2
    (0xE, 6),
    (0x4, 10),
    (0x11, 7),
    (0x24, 11),
    (0x10, 7),
    (0x25, 11),
    (0x13, 7),
    (0x5A, 12),
    (0x15, 8),
    (0x5B, 12),
    // last 1, runs 7–20, level 1
    (0x14, 8),
    (0x13, 8),
    (0x1A, 8),
    (0x15, 9),
    (0x14, 9),
    (0x13, 9),
    (0x12, 9),
    (0x11, 9),
    (0x26, 11),
    (0x27, 11),
    (0x5C, 12),
    (0x5D, 12),
    (0x5E, 12),
    (0x5F, 12),
];

/// The largest level of each run in [`INTRA_VLC`]: `[last][run]`, 0 past the last run.
pub const INTRA_LMAX: [&[u8]; 2] = [&[27, 10, 5, 4, 3, 3, 3, 3, 2, 2, 1, 1, 1, 1, 1], &[8, 3, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]];

/// Table B-17, inter TCOEF codes, in the order of [`INTER_LMAX`].
pub const INTER_VLC: [(u16, u8); 102] = [
    // last 0, run 0, levels 1–12
    (0x2, 2),
    (0xF, 4),
    (0x15, 6),
    (0x17, 7),
    (0x1F, 8),
    (0x25, 9),
    (0x24, 9),
    (0x21, 10),
    (0x20, 10),
    (0x7, 11),
    (0x6, 11),
    (0x20, 11),
    // last 0, run 1, levels 1–6
    (0x6, 3),
    (0x14, 6),
    (0x1E, 8),
    (0xF, 10),
    (0x21, 11),
    (0x50, 12),
    // last 0, run 2, levels 1–4
    (0xE, 4),
    (0x1D, 8),
    (0xE, 10),
    (0x51, 12),
    // last 0, runs 3–6, levels 1–3
    (0xD, 5),
    (0x23, 9),
    (0xD, 10),
    (0xC, 5),
    (0x22, 9),
    (0x52, 12),
    (0xB, 5),
    (0xC, 10),
    (0x53, 12),
    (0x13, 6),
    (0xB, 10),
    (0x54, 12),
    // last 0, runs 7–10, levels 1–2
    (0x12, 6),
    (0xA, 10),
    (0x11, 6),
    (0x9, 10),
    (0x10, 6),
    (0x8, 10),
    (0x16, 7),
    (0x55, 12),
    // last 0, runs 11–26, level 1
    (0x15, 7),
    (0x14, 7),
    (0x1C, 8),
    (0x1B, 8),
    (0x21, 9),
    (0x20, 9),
    (0x1F, 9),
    (0x1E, 9),
    (0x1D, 9),
    (0x1C, 9),
    (0x1B, 9),
    (0x1A, 9),
    (0x22, 11),
    (0x23, 11),
    (0x56, 12),
    (0x57, 12),
    // last 1, run 0, levels 1–3
    (0x7, 4),
    (0x19, 9),
    (0x5, 11),
    // last 1, run 1, levels 1–2
    (0xF, 6),
    (0x4, 11),
    // last 1, runs 2–40, level 1
    (0xE, 6),
    (0xD, 6),
    (0xC, 6),
    (0x13, 7),
    (0x12, 7),
    (0x11, 7),
    (0x10, 7),
    (0x1A, 8),
    (0x19, 8),
    (0x18, 8),
    (0x17, 8),
    (0x16, 8),
    (0x15, 8),
    (0x14, 8),
    (0x13, 8),
    (0x18, 9),
    (0x17, 9),
    (0x16, 9),
    (0x15, 9),
    (0x14, 9),
    (0x13, 9),
    (0x12, 9),
    (0x11, 9),
    (0x7, 10),
    (0x6, 10),
    (0x5, 10),
    (0x4, 10),
    (0x24, 11),
    (0x25, 11),
    (0x26, 11),
    (0x27, 11),
    (0x58, 12),
    (0x59, 12),
    (0x5A, 12),
    (0x5B, 12),
    (0x5C, 12),
    (0x5D, 12),
    (0x5E, 12),
    (0x5F, 12),
];

/// The largest level of each run in [`INTER_VLC`]: `[last][run]`.
pub const INTER_LMAX: [&[u8]; 2] = [
    &[12, 6, 4, 3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    &[3, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
];


/// The zigzag scan: `ZIGZAG[i]` is the raster position of the `i`-th coefficient.
pub const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47,
    55, 62, 63,
];

/// The alternate-horizontal scan (used with AC prediction from the block above).
pub const ALT_HORIZONTAL: [u8; 64] = [
    0, 1, 2, 3, 8, 9, 16, 17, 10, 11, 4, 5, 6, 7, 15, 14, 13, 12, 19, 18, 24, 25, 32, 33, 26, 27, 20, 21, 22, 23, 28, 29,
    30, 31, 34, 35, 40, 41, 48, 49, 42, 43, 36, 37, 38, 39, 44, 45, 46, 47, 50, 51, 56, 57, 58, 59, 52, 53, 54, 55, 60,
    61, 62, 63,
];

/// The alternate-vertical scan (used with AC prediction from the block on the left).
pub const ALT_VERTICAL: [u8; 64] = [
    0, 8, 16, 24, 1, 9, 2, 10, 17, 25, 32, 40, 48, 56, 57, 49, 41, 33, 26, 18, 3, 11, 4, 12, 19, 27, 34, 42, 50, 58, 35,
    43, 51, 59, 20, 28, 5, 13, 6, 14, 21, 29, 36, 44, 52, 60, 37, 45, 53, 61, 22, 30, 7, 15, 23, 31, 38, 46, 54, 62, 39,
    47, 55, 63,
];

/// Default intra quantisation matrix of the first inverse quantisation method (raster order).
pub const DEFAULT_INTRA_MATRIX: [u8; 64] = [
    8, 17, 18, 19, 21, 23, 25, 27, 17, 18, 19, 21, 23, 25, 27, 28, 20, 21, 22, 23, 24, 26, 28, 30, 21, 22, 23, 24, 26, 28,
    30, 32, 22, 23, 24, 26, 28, 30, 32, 35, 23, 24, 26, 28, 30, 32, 35, 38, 25, 26, 28, 30, 32, 35, 38, 41, 27, 28, 30,
    32, 35, 38, 41, 45,
];

/// Default non-intra quantisation matrix (raster order).
pub const DEFAULT_INTER_MATRIX: [u8; 64] = [
    16, 17, 18, 19, 20, 21, 22, 23, 17, 18, 19, 20, 21, 22, 23, 24, 18, 19, 20, 21, 22, 23, 24, 25, 19, 20, 21, 22, 23,
    24, 26, 27, 20, 21, 22, 23, 25, 26, 27, 28, 21, 22, 23, 24, 26, 27, 28, 30, 22, 23, 24, 26, 27, 28, 30, 31, 23, 24,
    25, 27, 28, 30, 31, 33,
];

/// A prefix-code lookup: the next `bits` bits index a table of (value, length); length 0 = no code.
pub struct Vlc {
    pub bits: u32,
    table: Vec<(i16, u8)>,
}

impl Vlc {
    pub fn new(codes: &[(u16, u8, i16)]) -> Vlc {
        let bits = codes.iter().map(|c| u32::from(c.1)).max().unwrap_or(1);
        let mut table = vec![(0i16, 0u8); 1 << bits];
        for &(code, len, value) in codes {
            let shift = bits - u32::from(len);
            let start = usize::from(code) << shift;
            for e in &mut table[start..start + (1 << shift)] {
                *e = (value, len);
            }
        }
        Vlc { bits, table }
    }

    /// The value and length for the next `bits` bits (`peek`, MSB first).
    #[inline]
    pub fn look(&self, peek: u32) -> (i16, u8) {
        self.table[peek as usize]
    }
}

fn indexed(t: &[(u16, u8)]) -> Vec<(u16, u8, i16)> {
    t.iter().enumerate().map(|(i, &(c, l))| (c, l, i as i16)).collect()
}

/// `mcbpc` of an I-VOP: `(mb_type - 3) * 4 + cbpc`, or -1 for the stuffing code.
pub fn mcbpc_intra() -> &'static Vlc {
    static T: std::sync::OnceLock<Vlc> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut v = indexed(&MCBPC_INTRA);
        v.push((1, 9, -1));
        Vlc::new(&v)
    })
}

/// `mcbpc` of a P-VOP: `mb_type * 4 + cbpc`, or -1 for the stuffing code.
pub fn mcbpc_inter() -> &'static Vlc {
    static T: std::sync::OnceLock<Vlc> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut v = indexed(&MCBPC_INTER);
        v.push((1, 9, -1));
        Vlc::new(&v)
    })
}

/// `cbpy` (the intra pattern; an inter macroblock inverts it).
pub fn cbpy() -> &'static Vlc {
    static T: std::sync::OnceLock<Vlc> = std::sync::OnceLock::new();
    T.get_or_init(|| Vlc::new(&indexed(&CBPY)))
}

/// `motion_code` magnitude (a sign bit follows every code but 0).
pub fn mvd() -> &'static Vlc {
    static T: std::sync::OnceLock<Vlc> = std::sync::OnceLock::new();
    T.get_or_init(|| Vlc::new(&indexed(&MVD)))
}

pub fn dc_size(luma: bool) -> &'static Vlc {
    static L: std::sync::OnceLock<Vlc> = std::sync::OnceLock::new();
    static C: std::sync::OnceLock<Vlc> = std::sync::OnceLock::new();
    if luma { L.get_or_init(|| Vlc::new(&indexed(&DC_SIZE_LUMA))) } else { C.get_or_init(|| Vlc::new(&indexed(&DC_SIZE_CHROMA))) }
}

/// A TCOEF table for decoding: the code gives `(last, run, level)`; `lmax` / `rmax` serve the escapes.
pub struct Tcoef {
    pub vlc: Vlc,
    /// `(last << 12 | run << 6 | level)` per value index; the escape is value -1.
    pub entries: Vec<u16>,
    lmax: [[u8; 64]; 2],
    rmax: [[i8; 32]; 2],
}

impl Tcoef {
    #[allow(clippy::needless_range_loop)]
    fn build(vlc: &[(u16, u8); 102], lmax: [&[u8]; 2]) -> Tcoef {
        let mut codes = Vec::new();
        let mut entries = Vec::new();
        let mut t_lmax = [[0u8; 64]; 2];
        let mut t_rmax = [[-1i8; 32]; 2];
        let mut it = vlc.iter();
        for (last, runs) in lmax.iter().enumerate() {
            for (run, &max) in runs.iter().enumerate() {
                t_lmax[last][run] = max;
                for level in 1..=usize::from(max) {
                    let &(code, len) = it.next().unwrap_or(&(0, 0));
                    codes.push((code, len, entries.len() as i16));
                    entries.push(((last as u16) << 12) | ((run as u16) << 6) | level as u16);
                    t_rmax[last][level] = t_rmax[last][level].max(run as i8);
                }
            }
        }
        codes.push((ESCAPE.0, ESCAPE.1, -1));
        Tcoef { vlc: Vlc::new(&codes), entries, lmax: t_lmax, rmax: t_rmax }
    }

    /// `LMAX(last, run)`, 0 when the table has no such run.
    pub fn lmax(&self, last: bool, run: usize) -> i32 {
        self.lmax[usize::from(last)].get(run).map_or(0, |&m| i32::from(m))
    }

    /// `RMAX(last, level)`, -1 when the table has no such level.
    pub fn rmax(&self, last: bool, level: i32) -> i32 {
        usize::try_from(level).ok().and_then(|l| self.rmax[usize::from(last)].get(l)).map_or(-1, |&r| i32::from(r))
    }
}

pub fn intra() -> &'static Tcoef {
    static T: std::sync::OnceLock<Tcoef> = std::sync::OnceLock::new();
    T.get_or_init(|| Tcoef::build(&INTRA_VLC, INTRA_LMAX))
}

pub fn inter() -> &'static Tcoef {
    static T: std::sync::OnceLock<Tcoef> = std::sync::OnceLock::new();
    T.get_or_init(|| Tcoef::build(&INTER_VLC, INTER_LMAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_are_permutations() {
        for s in [ZIGZAG, ALT_HORIZONTAL, ALT_VERTICAL] {
            let mut seen = [false; 64];
            for &z in &s {
                seen[z as usize] = true;
            }
            assert!(seen.iter().all(|&x| x));
        }
    }

    #[test]
    fn tcoef_lookup_finds_known_codes() {
        let t = inter();
        // "10" = last 0, run 0, level 1.
        let (v, l) = t.vlc.look(0b10 << (t.vlc.bits - 2));
        assert_eq!((t.entries[v as usize], l), (1, 2));
        let (v, l) = t.vlc.look(0b0000011 << (t.vlc.bits - 7));
        assert_eq!((v, l), (-1, 7));
        assert_eq!(t.lmax(false, 0), 12);
        assert_eq!(t.rmax(true, 1), 40);
        assert_eq!(intra().lmax(false, 0), 27);
    }
}
