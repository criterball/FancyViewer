//! Our own reader for the TIFF structure that EXIF is stored in (TIFF 6.0 and the EXIF standard, CIPA DC-008).
//!
//! A TIFF block starts with a byte-order mark ("II" little-endian or "MM" big-endian), a magic number and the
//! offset of the first IFD (image file directory). An IFD is a count followed by 12-byte entries
//! (tag, type, count, value or offset) and the offset of the next IFD. EXIF hangs three more IFDs off the
//! first one with pointer tags: Exif (0x8769), GPS (0x8825) and Interoperability (0xA005, inside Exif).
//!
//! The input is untrusted: every offset is checked against the block, each IFD is visited at most once
//! (no loops), and the number of IFDs, entries and value bytes is capped. Anything inconsistent is skipped,
//! never a panic.

/// Which directory an entry came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ifd {
    /// The main picture (IFD0).
    Image,
    /// The thumbnail (IFD1).
    Thumbnail,
    Exif,
    Gps,
    Interop,
}

/// A value, already in the machine's byte order.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Byte(Vec<u8>),
    Ascii(Vec<u8>),
    Short(Vec<u16>),
    Long(Vec<u32>),
    Rational(Vec<(u32, u32)>),
    SByte(Vec<i8>),
    Undefined(Vec<u8>),
    SShort(Vec<i16>),
    SLong(Vec<i32>),
    SRational(Vec<(i32, i32)>),
    Float(Vec<f32>),
    Double(Vec<f64>),
}

impl Val {
    /// The first value as an unsigned number (for enumerations and pointers).
    pub fn first_u32(&self) -> Option<u32> {
        match self {
            Val::Byte(v) | Val::Undefined(v) => v.first().map(|&x| x as u32),
            Val::Short(v) => v.first().map(|&x| x as u32),
            Val::Long(v) => v.first().copied(),
            Val::SByte(v) => v.first().and_then(|&x| u32::try_from(x).ok()),
            Val::SShort(v) => v.first().and_then(|&x| u32::try_from(x).ok()),
            Val::SLong(v) => v.first().and_then(|&x| u32::try_from(x).ok()),
            _ => None,
        }
    }

    /// Every value as a floating-point number (rationals divided out; a zero denominator gives nothing).
    pub fn floats(&self) -> Vec<f64> {
        match self {
            Val::Byte(v) | Val::Undefined(v) => v.iter().map(|&x| x as f64).collect(),
            Val::Short(v) => v.iter().map(|&x| x as f64).collect(),
            Val::Long(v) => v.iter().map(|&x| x as f64).collect(),
            Val::SByte(v) => v.iter().map(|&x| x as f64).collect(),
            Val::SShort(v) => v.iter().map(|&x| x as f64).collect(),
            Val::SLong(v) => v.iter().map(|&x| x as f64).collect(),
            Val::Rational(v) => v.iter().filter(|r| r.1 != 0).map(|&(n, d)| n as f64 / d as f64).collect(),
            Val::SRational(v) => v.iter().filter(|r| r.1 != 0).map(|&(n, d)| n as f64 / d as f64).collect(),
            Val::Float(v) => v.iter().map(|&x| x as f64).collect(),
            Val::Double(v) => v.clone(),
            Val::Ascii(_) => Vec::new(),
        }
    }

    pub fn first_f64(&self) -> Option<f64> {
        self.floats().first().copied()
    }

    /// The raw bytes of a byte-like value (Byte, Undefined, Ascii).
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Val::Byte(v) | Val::Undefined(v) | Val::Ascii(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub ifd: Ifd,
    pub tag: u16,
    pub val: Val,
}

/// What was read: the entries, and whether the block was little-endian (UCS-2 text follows it).
#[derive(Debug, Default)]
pub struct Tiff {
    pub entries: Vec<Entry>,
    pub little_endian: bool,
}

impl Tiff {
    pub fn get(&self, ifd: Ifd, tag: u16) -> Option<&Val> {
        self.entries.iter().find(|e| e.ifd == ifd && e.tag == tag).map(|e| &e.val)
    }
}

const MAX_IFDS: usize = 16;
const MAX_ENTRIES: usize = 1000;
/// Values larger than this are left out (preview pictures, maker notes): the panel shows text, not blobs.
const MAX_VALUE: usize = 1 << 20;

pub const EXIF_POINTER: u16 = 0x8769;
pub const GPS_POINTER: u16 = 0x8825;
pub const INTEROP_POINTER: u16 = 0xA005;

struct Bytes<'a> {
    d: &'a [u8],
    le: bool,
}

impl Bytes<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.d.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.d.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
    fn u64(&self, at: usize) -> Option<u64> {
        let b: [u8; 8] = self.d.get(at..at.checked_add(8)?)?.try_into().ok()?;
        Some(if self.le { u64::from_le_bytes(b) } else { u64::from_be_bytes(b) })
    }
}

/// Size in bytes of one value of each TIFF type (1–12); `None` for unknown types.
fn type_size(t: u16) -> Option<usize> {
    Some(match t {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

fn read_val(b: &Bytes, typ: u16, count: usize, at: usize) -> Option<Val> {
    let n = |size: usize| (0..count).map(move |i| at + i * size);
    Some(match typ {
        1 => Val::Byte(b.d.get(at..at + count)?.to_vec()),
        2 => Val::Ascii(b.d.get(at..at + count)?.to_vec()),
        7 => Val::Undefined(b.d.get(at..at + count)?.to_vec()),
        6 => Val::SByte(b.d.get(at..at + count)?.iter().map(|&x| x as i8).collect()),
        3 => Val::Short(n(2).map(|p| b.u16(p)).collect::<Option<_>>()?),
        8 => Val::SShort(n(2).map(|p| b.u16(p).map(|x| x as i16)).collect::<Option<_>>()?),
        4 => Val::Long(n(4).map(|p| b.u32(p)).collect::<Option<_>>()?),
        9 => Val::SLong(n(4).map(|p| b.u32(p).map(|x| x as i32)).collect::<Option<_>>()?),
        5 => Val::Rational(n(8).map(|p| Some((b.u32(p)?, b.u32(p + 4)?))).collect::<Option<_>>()?),
        10 => Val::SRational(n(8).map(|p| Some((b.u32(p)? as i32, b.u32(p + 4)? as i32))).collect::<Option<_>>()?),
        11 => Val::Float(n(4).map(|p| b.u32(p).map(f32::from_bits)).collect::<Option<_>>()?),
        12 => Val::Double(n(8).map(|p| b.u64(p).map(f64::from_bits)).collect::<Option<_>>()?),
        _ => return None,
    })
}

/// Read a TIFF block (the bytes after "Exif\0\0" in a JPEG, a PNG eXIf chunk, or a whole TIFF / RAW file).
/// `None` when it is not a TIFF block at all.
pub fn parse(d: &[u8]) -> Option<Tiff> {
    let le = match d.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let b = Bytes { d, le };
    // 42 = TIFF. Olympus ORF uses 0x4F52 / 0x5352 and Panasonic RW2 0x55, with the same layout.
    if !matches!(b.u16(2)?, 42 | 0x4F52 | 0x5352 | 0x55) {
        return None;
    }
    let mut out = Tiff { entries: Vec::new(), little_endian: le };
    let mut queue: Vec<(usize, Ifd)> = vec![(b.u32(4)? as usize, Ifd::Image)];
    let mut seen: Vec<usize> = Vec::new();
    while let Some((off, ifd)) = queue.pop() {
        if off < 8 || seen.contains(&off) || seen.len() >= MAX_IFDS {
            continue;
        }
        seen.push(off);
        let Some(count) = b.u16(off) else { continue };
        let count = (count as usize).min(MAX_ENTRIES);
        for i in 0..count {
            let e = off + 2 + i * 12;
            let (Some(tag), Some(typ), Some(n)) = (b.u16(e), b.u16(e + 2), b.u32(e + 4)) else { break };
            let Some(size) = type_size(typ) else { continue };
            let Some(total) = (n as usize).checked_mul(size).filter(|&t| t <= MAX_VALUE) else { continue };
            let at = if total <= 4 {
                e + 8
            } else {
                match b.u32(e + 8) {
                    Some(o) => o as usize,
                    None => continue,
                }
            };
            if at.checked_add(total).is_none_or(|end| end > d.len()) {
                continue;
            }
            let Some(val) = read_val(&b, typ, n as usize, at) else { continue };
            let pointer = match (ifd, tag) {
                (Ifd::Image, EXIF_POINTER) => Some(Ifd::Exif),
                (Ifd::Image, GPS_POINTER) => Some(Ifd::Gps),
                (Ifd::Exif, INTEROP_POINTER) => Some(Ifd::Interop),
                _ => None,
            };
            if let Some(next) = pointer {
                if let Some(p) = val.first_u32() {
                    queue.push((p as usize, next));
                }
                continue;
            }
            out.entries.push(Entry { ifd, tag, val });
        }
        // IFD0 is followed by IFD1, the thumbnail. Further images (multi-page TIFF) are not shown.
        if ifd == Ifd::Image
            && let Some(next) = b.u32(off + 2 + count * 12)
            && next != 0
        {
            queue.push((next as usize, Ifd::Thumbnail));
        }
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One test entry: (tag, type, count, value bytes in the block's byte order).
    pub type TestEntry = (u16, u16, u32, Vec<u8>);

    /// A tiny TIFF builder for tests.
    pub fn build(le: bool, ifds: &[(Ifd, Vec<TestEntry>)]) -> Vec<u8> {
        let w16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let w32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut d: Vec<u8> = if le { b"II".to_vec() } else { b"MM".to_vec() };
        d.extend(w16(42));
        d.extend(w32(8));
        // Lay out: IFD0, then the other IFDs, each followed by its long values.
        let mut offsets = Vec::new();
        let mut at = 8usize;
        for (_, entries) in ifds {
            offsets.push(at);
            let longs: usize = entries.iter().map(|e| if e.3.len() > 4 { e.3.len() + e.3.len() % 2 } else { 0 }).sum();
            at += 2 + entries.len() * 12 + 4 + longs;
        }
        for (k, (ifd, entries)) in ifds.iter().enumerate() {
            let base = offsets[k];
            let mut extra = base + 2 + entries.len() * 12 + 4;
            let mut tail = Vec::new();
            d.extend(w16(entries.len() as u16));
            for (tag, typ, count, bytes) in entries {
                let mut bytes = bytes.clone();
                // Pointer tags get the offset of the IFD they point to.
                let target = match *tag {
                    EXIF_POINTER => ifds.iter().position(|x| x.0 == Ifd::Exif),
                    GPS_POINTER => ifds.iter().position(|x| x.0 == Ifd::Gps),
                    INTEROP_POINTER => ifds.iter().position(|x| x.0 == Ifd::Interop),
                    _ => None,
                };
                if let Some(t) = target {
                    bytes = w32(offsets[t] as u32).to_vec();
                }
                d.extend(w16(*tag));
                d.extend(w16(*typ));
                d.extend(w32(*count));
                if bytes.len() <= 4 {
                    let mut v = bytes.clone();
                    v.resize(4, 0);
                    d.extend(v);
                } else {
                    d.extend(w32(extra as u32));
                    let mut v = bytes.clone();
                    if v.len() % 2 == 1 {
                        v.push(0);
                    }
                    extra += v.len();
                    tail.extend(v);
                }
            }
            let next = if *ifd == Ifd::Image {
                ifds.iter().position(|x| x.0 == Ifd::Thumbnail).map_or(0, |t| offsets[t] as u32)
            } else {
                0
            };
            d.extend(w32(next));
            d.extend(tail);
        }
        d
    }

    pub fn rational(le: bool, n: u32, dd: u32) -> Vec<u8> {
        let w32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
        [w32(n), w32(dd)].concat()
    }

    #[test]
    fn both_byte_orders_and_the_exif_ifd() {
        for le in [true, false] {
            let s = |v: u16| if le { v.to_le_bytes().to_vec() } else { v.to_be_bytes().to_vec() };
            let d = build(
                le,
                &[
                    (
                        Ifd::Image,
                        vec![
                            (0x010F, 2, 6, b"Canon\0".to_vec()),
                            (0x0112, 3, 1, s(6)),
                            (EXIF_POINTER, 4, 1, vec![0; 4]),
                        ],
                    ),
                    (Ifd::Exif, vec![(0x829A, 5, 1, rational(le, 1, 250))]),
                ],
            );
            let t = parse(&d).unwrap();
            assert_eq!(t.little_endian, le);
            assert_eq!(t.get(Ifd::Image, 0x010F), Some(&Val::Ascii(b"Canon\0".to_vec())));
            assert_eq!(t.get(Ifd::Image, 0x0112).and_then(Val::first_u32), Some(6));
            assert_eq!(t.get(Ifd::Exif, 0x829A), Some(&Val::Rational(vec![(1, 250)])));
        }
    }

    #[test]
    fn hostile_blocks_are_survived() {
        assert!(parse(b"").is_none());
        assert!(parse(b"XX*\0").is_none());
        // The first IFD points at itself as its own Exif IFD, and claims 65535 entries.
        let mut d = b"II*\0\x08\0\0\0".to_vec();
        d.extend(0xFFFFu16.to_le_bytes());
        d.extend(EXIF_POINTER.to_le_bytes());
        d.extend(4u16.to_le_bytes());
        d.extend(1u32.to_le_bytes());
        d.extend(8u32.to_le_bytes());
        // A value far outside the block, and a huge count.
        d.extend(0x010Fu16.to_le_bytes());
        d.extend(2u16.to_le_bytes());
        d.extend(0xFFFF_FFF0u32.to_le_bytes());
        d.extend(0x7FFF_FFF0u32.to_le_bytes());
        let t = parse(&d).unwrap();
        assert!(t.entries.is_empty());
        // Every truncation of a valid block is fine too.
        let ok = build(true, &[(Ifd::Image, vec![(0x010F, 2, 6, b"Canon\0".to_vec())])]);
        for n in 0..ok.len() {
            let _ = parse(&ok[..n]);
        }
    }
}
