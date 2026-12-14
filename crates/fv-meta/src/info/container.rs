//! Where the metadata sits in each file type, and the picture's own facts (size, encoding).
//!
//! * JPEG: marker segments up to the image data — APP1 "Exif", APP1 XMP, APP13 Photoshop/IPTC, COM, SOFn.
//! * PNG: chunks — IHDR, eXIf, iTXt "XML:com.adobe.xmp", tEXt / iTXt text, pHYs.
//! * WebP: RIFF chunks — VP8X / VP8 / VP8L size, EXIF, "XMP ".
//! * TIFF and TIFF-based RAW: the file is the TIFF block.
//! * HEIC / HEIF / AVIF (ISO base media file format): the `meta` box lists items (`iinf`), where their bytes
//!   are (`iloc`) and their properties (`iprp`/`ispe` for the size); the Exif item starts with a 4-byte offset
//!   to its TIFF header, XMP is a `mime` item of type application/rdf+xml.
//! * Canon CR3: TIFF blocks in the `CMT1` (image), `CMT2` (Exif) and `CMT4` (GPS) boxes inside `moov/uuid`.
//! * GIF, BMP: the size from the header.
//!
//! Everything is read with seeks and size caps; a broken file gives less information, never a panic.

use super::tiff::{self, Ifd, Tiff};
use fv_scan::Format;
use std::io::{Read, Seek, SeekFrom};

/// Largest piece of metadata read into memory (an XMP packet, an Exif block, a `meta` box).
const MAX_PIECE: u64 = 4 << 20;
/// TIFF-based RAW files: how much of the start is read (the IFDs sit near the start).
const MAX_TIFF: u64 = 64 << 20;

#[derive(Default, Debug)]
pub struct Found {
    pub tiff: Option<Tiff>,
    /// The raw TIFF block `tiff` was read from (offsets in it, such as the thumbnail's, point into this).
    pub exif_block: Option<Vec<u8>>,
    pub xmp: Vec<Vec<u8>>,
    pub iim: Option<Vec<u8>>,
    pub comment: Option<String>,
    pub size: Option<(u32, u32)>,
    /// Facts about the file itself: (group, name, value).
    pub props: Vec<(String, String, String)>,
}

impl Found {
    fn set_tiff(&mut self, block: &[u8]) {
        if let Some(t) = tiff::parse(block) {
            self.tiff = Some(t);
            self.exif_block = Some(block.to_vec());
        }
    }

    fn prop(&mut self, group: &str, name: &str, value: impl Into<String>) {
        let v = value.into();
        if !v.is_empty() {
            self.props.push((group.into(), name.into(), v));
        }
    }
}

trait Src: Read + Seek {}
impl<T: Read + Seek> Src for T {}

fn read_at(r: &mut dyn Src, at: u64, len: u64) -> Option<Vec<u8>> {
    if len > MAX_PIECE {
        return None;
    }
    r.seek(SeekFrom::Start(at)).ok()?;
    let mut v = vec![0u8; len as usize];
    r.read_exact(&mut v).ok()?;
    Some(v)
}

pub fn read<R: Read + Seek>(r: &mut R, format: Format, file_len: u64) -> Found {
    let mut f = Found::default();
    let r: &mut dyn Src = r;
    match format {
        Format::Jpeg => jpeg(r, &mut f),
        Format::Png => png(r, &mut f),
        Format::Webp => webp(r, &mut f),
        Format::Tiff => {
            let mut d = Vec::new();
            if r.seek(SeekFrom::Start(0)).is_ok()
                && r.take(MAX_TIFF.min(file_len)).read_to_end(&mut d).is_ok()
                && let Some(t) = tiff::parse(&d)
            {
                // The whole file is the block: moved, not copied.
                f.tiff = Some(t);
                f.exif_block = Some(d);
            }
        }
        Format::Heif | Format::Avif => heif(r, &mut f, file_len),
        Format::Cr3 => cr3(r, &mut f, file_len),
        Format::Gif => {
            if let Some(h) = read_at(r, 0, 10) {
                f.size = Some((u16::from_le_bytes([h[6], h[7]]) as u32, u16::from_le_bytes([h[8], h[9]]) as u32));
                f.prop("GIF", "GIFVersion", String::from_utf8_lossy(&h[3..6]).into_owned());
            }
        }
        Format::Bmp => {
            if let Some(h) = read_at(r, 0, 30) {
                let w = i32::from_le_bytes([h[18], h[19], h[20], h[21]]).unsigned_abs();
                let hh = i32::from_le_bytes([h[22], h[23], h[24], h[25]]).unsigned_abs();
                f.size = Some((w, hh));
                f.prop("BMP", "BitsPerPixel", u16::from_le_bytes([h[28], h[29]]).to_string());
            }
        }
        _ => {}
    }
    f
}

// ---------------------------------------------------------------- JPEG

fn jpeg(r: &mut dyn Src, f: &mut Found) {
    const XMP_SIG: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let Some(soi) = read_at(r, 0, 2) else { return };
    if soi != [0xFF, 0xD8] {
        return;
    }
    let mut at = 2u64;
    for _ in 0..1024 {
        let Some(m) = read_at(r, at, 2) else { return };
        if m[0] != 0xFF {
            return;
        }
        let marker = m[1];
        if marker == 0xFF {
            at += 1; // fill byte
            continue;
        }
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            at += 2; // markers without a length
            continue;
        }
        if marker == 0xDA || marker == 0xD9 {
            return; // image data or the end: no more metadata
        }
        let Some(l) = read_at(r, at + 2, 2) else { return };
        let len = u16::from_be_bytes([l[0], l[1]]) as u64;
        if len < 2 {
            return;
        }
        let body = at + 4;
        let size = len - 2;
        let wanted =
            matches!(marker, 0xE0 | 0xE1 | 0xED | 0xFE | 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF);
        if wanted && let Some(d) = read_at(r, body, size) {
            match marker {
                0xE0 if d.starts_with(b"JFIF\0") && d.len() >= 7 => {
                    f.prop("JFIF", "JFIFVersion", format!("{}.{:02}", d[5], d[6]))
                }
                0xE1 if d.starts_with(b"Exif\0\0") && f.tiff.is_none() => f.set_tiff(&d[6..]),
                0xE1 if d.starts_with(XMP_SIG) => f.xmp.push(d[XMP_SIG.len()..].to_vec()),
                0xED if d.starts_with(b"Photoshop 3.0\0") && f.iim.is_none() => {
                    f.iim = super::iptc::from_photoshop(&d[14..]).map(<[u8]>::to_vec);
                }
                0xFE => {
                    let s = String::from_utf8(d.clone()).unwrap_or_else(|_| d.iter().map(|&c| c as char).collect());
                    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
                    if !s.is_empty() {
                        f.comment = Some(s);
                    }
                }
                0xC0..=0xCF if d.len() >= 6 => {
                    let h = u16::from_be_bytes([d[1], d[2]]) as u32;
                    let w = u16::from_be_bytes([d[3], d[4]]) as u32;
                    f.size = Some((w, h));
                    let process = match marker {
                        0xC0 => "Baseline DCT",
                        0xC1 => "Extended sequential DCT",
                        0xC2 => "Progressive DCT",
                        0xC3 => "Lossless",
                        _ => "Other",
                    };
                    f.prop("JPEG", "EncodingProcess", process);
                    f.prop("JPEG", "BitsPerSample", d[0].to_string());
                    f.prop("JPEG", "ColorComponents", d[5].to_string());
                }
                _ => {}
            }
        }
        at = body + size;
    }
}

// ---------------------------------------------------------------- PNG

fn png(r: &mut dyn Src, f: &mut Found) {
    let Some(sig) = read_at(r, 0, 8) else { return };
    if sig != b"\x89PNG\r\n\x1a\n" {
        return;
    }
    let mut at = 8u64;
    for _ in 0..10_000 {
        let Some(h) = read_at(r, at, 8) else { return };
        let len = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        let kind = [h[4], h[5], h[6], h[7]];
        let body = at + 8;
        let wanted = matches!(&kind, b"IHDR" | b"eXIf" | b"iTXt" | b"tEXt" | b"pHYs");
        if wanted && let Some(d) = read_at(r, body, len) {
            match &kind {
                b"IHDR" if d.len() >= 13 => {
                    let w = u32::from_be_bytes([d[0], d[1], d[2], d[3]]);
                    let hh = u32::from_be_bytes([d[4], d[5], d[6], d[7]]);
                    f.size = Some((w, hh));
                    f.prop("PNG", "BitDepth", d[8].to_string());
                    let colour = match d[9] {
                        0 => "Greyscale",
                        2 => "RGB",
                        3 => "Palette",
                        4 => "Greyscale with alpha",
                        6 => "RGB with alpha",
                        _ => "Other",
                    };
                    f.prop("PNG", "ColorType", colour);
                    f.prop("PNG", "Interlace", if d[12] == 1 { "Adam7" } else { "None" });
                }
                b"eXIf" if f.tiff.is_none() => f.set_tiff(&d),
                b"pHYs" if d.len() >= 9 && d[8] == 1 => {
                    let ppm = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as f64;
                    f.prop("PNG", "Resolution", format!("{} dpi", super::exiftags::num(ppm * 0.0254, 0)));
                }
                b"tEXt" => {
                    if let Some(z) = d.iter().position(|&c| c == 0) {
                        let key: String = d[..z].iter().map(|&c| c as char).collect();
                        let val: String = d[z + 1..].iter().map(|&c| c as char).collect();
                        f.prop("PNG", &key, val.trim().to_string());
                    }
                }
                b"iTXt" => {
                    // keyword \0 compressed? method language \0 translated keyword \0 text
                    let Some(z) = d.iter().position(|&c| c == 0) else {
                        continue_chunk(&mut at, body, len);
                        continue;
                    };
                    let key = String::from_utf8_lossy(&d[..z]).into_owned();
                    let compressed = d.get(z + 1).copied().unwrap_or(1) != 0;
                    let rest = d.get(z + 3..).unwrap_or(&[]);
                    let mut parts = rest.splitn(3, |&c| c == 0);
                    let (_lang, _tr, text) = (parts.next(), parts.next(), parts.next().unwrap_or(&[]));
                    if !compressed {
                        if key == "XML:com.adobe.xmp" {
                            f.xmp.push(text.to_vec());
                        } else {
                            f.prop("PNG", &key, String::from_utf8_lossy(text).trim().to_string());
                        }
                    }
                }
                _ => {}
            }
        }
        if &kind == b"IEND" {
            return;
        }
        continue_chunk(&mut at, body, len);
    }
}

fn continue_chunk(at: &mut u64, body: u64, len: u64) {
    *at = body + len + 4; // data and CRC
}

// ---------------------------------------------------------------- WebP

fn webp(r: &mut dyn Src, f: &mut Found) {
    let Some(h) = read_at(r, 0, 12) else { return };
    if &h[0..4] != b"RIFF" || &h[8..12] != b"WEBP" {
        return;
    }
    let end = 8 + u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64;
    let mut at = 12u64;
    for _ in 0..1000 {
        if at + 8 > end {
            return;
        }
        let Some(c) = read_at(r, at, 8) else { return };
        let len = u32::from_le_bytes([c[4], c[5], c[6], c[7]]) as u64;
        let kind = [c[0], c[1], c[2], c[3]];
        let body = at + 8;
        let small = if matches!(&kind, b"VP8 " | b"VP8L") { len.min(30) } else { len };
        if matches!(&kind, b"VP8X" | b"VP8 " | b"VP8L" | b"EXIF" | b"XMP " | b"ANIM")
            && let Some(d) = read_at(r, body, small)
        {
            let u24 = |i: usize| d[i] as u32 | (d[i + 1] as u32) << 8 | (d[i + 2] as u32) << 16;
            match &kind {
                b"VP8X" if d.len() >= 10 => f.size = Some((u24(4) + 1, u24(7) + 1)),
                b"VP8 " if d.len() >= 10 && f.size.is_none() => {
                    let w = u16::from_le_bytes([d[6], d[7]]) as u32 & 0x3FFF;
                    let hh = u16::from_le_bytes([d[8], d[9]]) as u32 & 0x3FFF;
                    f.size = Some((w, hh));
                    f.prop("WebP", "Compression", "Lossy");
                }
                b"VP8L" if d.len() >= 5 && d[0] == 0x2F && f.size.is_none() => {
                    let b = u32::from_le_bytes([d[1], d[2], d[3], d[4]]);
                    f.size = Some(((b & 0x3FFF) + 1, ((b >> 14) & 0x3FFF) + 1));
                    f.prop("WebP", "Compression", "Lossless");
                }
                b"EXIF" if f.tiff.is_none() => {
                    let tiff_bytes = d.strip_prefix(b"Exif\0\0").unwrap_or(&d);
                    f.set_tiff(tiff_bytes);
                }
                b"XMP " => f.xmp.push(d.clone()),
                b"ANIM" => f.prop("WebP", "Animated", "Yes"),
                _ => {}
            }
        }
        at = body + len + len % 2;
    }
}

// ---------------------------------------------------------------- ISO base media (HEIC, AVIF, CR3)

struct BoxHead {
    kind: [u8; 4],
    /// Where the box's contents start and end.
    body: u64,
    end: u64,
}

fn box_at(r: &mut dyn Src, at: u64, limit: u64) -> Option<BoxHead> {
    let h = read_at(r, at, 8)?;
    let size32 = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
    let kind = [h[4], h[5], h[6], h[7]];
    let (size, head) = match size32 {
        1 => (u64::from_be_bytes(read_at(r, at + 8, 8)?.try_into().ok()?), 16),
        0 => (limit - at, 8),
        s => (s, 8),
    };
    if size < head || at.checked_add(size)? > limit {
        return None;
    }
    Some(BoxHead { kind, body: at + head, end: at + size })
}

/// The boxes directly inside `[from, to)` (at most 1000).
fn children(r: &mut dyn Src, from: u64, to: u64) -> Vec<BoxHead> {
    let mut v = Vec::new();
    let mut at = from;
    while at + 8 <= to && v.len() < 1000 {
        let Some(b) = box_at(r, at, to) else { break };
        at = b.end;
        v.push(b);
    }
    v
}

/// Boxes inside an in-memory buffer: (kind, start of contents, end).
fn mem_children(d: &[u8], from: usize, to: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut v = Vec::new();
    let mut at = from;
    while at + 8 <= to.min(d.len()) && v.len() < 1000 {
        let size = u32::from_be_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]) as usize;
        let kind = [d[at + 4], d[at + 5], d[at + 6], d[at + 7]];
        if size < 8 || at + size > to.min(d.len()) {
            break;
        }
        v.push((kind, at + 8, at + size));
        at += size;
    }
    v
}

struct Reader<'a> {
    d: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn n(&mut self, bytes: usize) -> Option<u64> {
        let s = self.d.get(self.at..self.at + bytes)?;
        self.at += bytes;
        Some(s.iter().fold(0u64, |a, &b| a << 8 | b as u64))
    }
    fn cstr(&mut self) -> Option<String> {
        let rest = self.d.get(self.at..)?;
        let z = rest.iter().position(|&c| c == 0)?;
        self.at += z + 1;
        Some(String::from_utf8_lossy(&rest[..z]).into_owned())
    }
}

/// Item id → (type, content type) from `iinf`.
fn iinf(d: &[u8], body: usize, end: usize) -> Vec<(u32, [u8; 4], String)> {
    let mut out = Vec::new();
    let mut r = Reader { d: &d[..end], at: body };
    let Some(version) = r.n(1) else { return out };
    r.at += 3;
    let count_bytes = if version == 0 { 2 } else { 4 };
    if r.n(count_bytes).is_none() {
        return out;
    }
    for (kind, b, e) in mem_children(d, r.at, end) {
        if &kind != b"infe" {
            continue;
        }
        let mut x = Reader { d: &d[..e], at: b };
        let Some(v) = x.n(1) else { continue };
        x.at += 3;
        if v < 2 {
            continue; // old layout without item types
        }
        let id = if v == 2 { x.n(2) } else { x.n(4) };
        let (Some(id), Some(_prot), Some(t)) = (id, x.n(2), x.n(4)) else { continue };
        let kind = (t as u32).to_be_bytes();
        let _name = x.cstr();
        let content = if &kind == b"mime" { x.cstr().unwrap_or_default() } else { String::new() };
        out.push((id as u32, kind, content));
    }
    out
}

/// Item id → (construction method, extents as (offset, length)) from `iloc`.
/// (item id, construction method, extents as (offset, length)).
type Loc = (u32, u8, Vec<(u64, u64)>);

fn iloc(d: &[u8], body: usize, end: usize) -> Vec<Loc> {
    let mut out = Vec::new();
    let mut r = Reader { d: &d[..end], at: body };
    let Some(version) = r.n(1) else { return out };
    r.at += 3;
    let (Some(a), Some(b)) = (r.n(1), r.n(1)) else { return out };
    let (off_size, len_size, base_size) = ((a >> 4) as usize, (a & 15) as usize, (b >> 4) as usize);
    let index_size = if version == 1 || version == 2 { (b & 15) as usize } else { 0 };
    let count = if version < 2 { r.n(2) } else { r.n(4) };
    let Some(count) = count else { return out };
    for _ in 0..count.min(10_000) {
        let id = if version < 2 { r.n(2) } else { r.n(4) };
        let Some(id) = id else { break };
        let method = if version == 1 || version == 2 { r.n(2).map(|m| (m & 15) as u8) } else { Some(0) };
        let (Some(method), Some(_dref)) = (method, r.n(2)) else { break };
        let Some(base) = r.n(base_size) else { break };
        let Some(n) = r.n(2) else { break };
        let mut ext = Vec::new();
        for _ in 0..n.min(1000) {
            if index_size > 0 && r.n(index_size).is_none() {
                break;
            }
            let (Some(o), Some(l)) = (r.n(off_size), r.n(len_size)) else { break };
            ext.push((base + o, l));
        }
        out.push((id as u32, method, ext));
    }
    out
}

fn heif(r: &mut dyn Src, f: &mut Found, file_len: u64) {
    let top = children(r, 0, file_len);
    if let Some(ftyp) = top.iter().find(|b| &b.kind == b"ftyp")
        && let Some(d) = read_at(r, ftyp.body, 4)
    {
        f.prop("HEIF", "MajorBrand", String::from_utf8_lossy(&d).trim().to_string());
    }
    let Some(meta) = top.iter().find(|b| &b.kind == b"meta") else { return };
    let Some(d) = read_at(r, meta.body, meta.end - meta.body) else { return };
    // `meta` is a full box: version and flags first.
    let boxes = mem_children(&d, 4, d.len());
    let find = |k: &[u8; 4]| boxes.iter().find(|b| &b.0 == k).map(|b| (b.1, b.2));
    let items = find(b"iinf").map(|(b, e)| iinf(&d, b, e)).unwrap_or_default();
    let locs = find(b"iloc").map(|(b, e)| iloc(&d, b, e)).unwrap_or_default();
    let idat = find(b"idat");
    // The biggest `ispe` is the full picture (tiles and thumbnails are smaller).
    if let Some((b, e)) = find(b"iprp") {
        for (k, pb, pe) in mem_children(&d, b, e) {
            if &k != b"ipco" {
                continue;
            }
            for (k2, sb, _) in mem_children(&d, pb, pe) {
                if &k2 == b"ispe" && sb + 12 <= d.len() {
                    let w = u32::from_be_bytes(d[sb + 4..sb + 8].try_into().unwrap_or_default());
                    let h = u32::from_be_bytes(d[sb + 8..sb + 12].try_into().unwrap_or_default());
                    if f.size.is_none_or(|(a, bb)| (w as u64 * h as u64) > (a as u64 * bb as u64)) {
                        f.size = Some((w, h));
                    }
                }
            }
        }
    }
    let item_bytes = |id: u32, r: &mut dyn Src| -> Option<Vec<u8>> {
        let (_, method, ext) = locs.iter().find(|l| l.0 == id)?;
        let mut out = Vec::new();
        for &(o, l) in ext {
            if out.len() as u64 + l > MAX_PIECE {
                return None;
            }
            match method {
                0 => out.extend(read_at(r, o, l)?),
                1 => {
                    let (ib, ie) = idat?;
                    out.extend(d.get(ib + o as usize..(ib + o as usize).checked_add(l as usize)?.min(ie))?);
                }
                _ => return None,
            }
        }
        Some(out)
    };
    for (id, kind, content) in &items {
        if kind == b"Exif" && f.tiff.is_none() {
            if let Some(b) = item_bytes(*id, r)
                && b.len() > 4
            {
                let skip = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
                if let Some(block) = b.get(4 + skip..) {
                    f.set_tiff(block);
                }
            }
        } else if kind == b"mime"
            && content.starts_with("application/rdf+xml")
            && let Some(b) = item_bytes(*id, r)
        {
            f.xmp.push(b);
        }
    }
}

fn cr3(r: &mut dyn Src, f: &mut Found, file_len: u64) {
    const CANON: [u8; 16] =
        [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];
    let top = children(r, 0, file_len);
    let Some(moov) = top.iter().find(|b| &b.kind == b"moov") else { return };
    for b in children(r, moov.body, moov.end) {
        if &b.kind != b"uuid" || read_at(r, b.body, 16).as_deref() != Some(&CANON[..]) {
            continue;
        }
        let mut all = Tiff::default();
        for c in children(r, b.body + 16, b.end) {
            let as_ifd = match &c.kind {
                b"CMT1" => Ifd::Image,
                b"CMT2" => Ifd::Exif,
                b"CMT4" => Ifd::Gps,
                _ => continue,
            };
            let Some(t) = read_at(r, c.body, c.end - c.body).and_then(|d| tiff::parse(&d)) else { continue };
            all.little_endian = t.little_endian;
            // Each CMT box is its own TIFF block whose first IFD is the one named above.
            all.entries.extend(t.entries.into_iter().filter(|e| e.ifd == Ifd::Image).map(|mut e| {
                e.ifd = as_ifd;
                e
            }));
        }
        f.tiff = Some(all);
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn truncated_files_give_less_not_a_panic() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x10, b'E', b'x', b'i', b'f', 0, 0, b'I', b'I'];
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0";
        let webp = b"RIFF\x20\0\0\0WEBPVP8X\x0a\0\0\0";
        let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic\0\0\x10\0meta";
        for (bytes, fmt) in [
            (&jpeg[..], Format::Jpeg),
            (&png[..], Format::Png),
            (&webp[..], Format::Webp),
            (&heic[..], Format::Heif),
            (&heic[..], Format::Cr3),
            (&b"GIF8"[..], Format::Gif),
            (&b"BM"[..], Format::Bmp),
        ] {
            for n in 0..=bytes.len() {
                let _ = read(&mut Cursor::new(&bytes[..n]), fmt, n as u64);
            }
        }
    }
}

#[cfg(test)]
mod more_tests {
    use super::super::tiff::tests::{build, rational};
    use super::*;
    use std::io::Cursor;

    fn exif_block() -> Vec<u8> {
        build(
            true,
            &[
                (
                    Ifd::Image,
                    vec![(0x010F, 2, 5, b"Cam1\0".to_vec()), (super::super::tiff::EXIF_POINTER, 4, 1, vec![0; 4])],
                ),
                (Ifd::Exif, vec![(0x829D, 5, 1, rational(true, 28, 10))]),
            ],
        )
    }

    #[test]
    fn webp_with_exif_and_xmp() {
        let exif = exif_block();
        let xmp = br#"<x:xmpmeta><rdf:RDF><rdf:Description xmp:Rating="3"/></rdf:RDF></x:xmpmeta>"#;
        let mut chunks = Vec::new();
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            chunks.extend(kind);
            chunks.extend((data.len() as u32).to_le_bytes());
            chunks.extend(data);
            if data.len() % 2 == 1 {
                chunks.push(0);
            }
        };
        // VP8X: flags, 3 reserved bytes, width-1 and height-1 as 24-bit numbers (here 800 x 600).
        chunk(b"VP8X", &[0x0C, 0, 0, 0, 0x1F, 0x03, 0, 0x57, 0x02, 0]);
        chunk(b"EXIF", &exif);
        chunk(b"XMP ", xmp);
        let mut file = b"RIFF".to_vec();
        file.extend(((chunks.len() + 4) as u32).to_le_bytes());
        file.extend(b"WEBP");
        file.extend(&chunks);
        let f = read(&mut Cursor::new(&file), Format::Webp, file.len() as u64);
        assert_eq!(f.size, Some((800, 600)));
        let t = f.tiff.unwrap();
        assert_eq!(
            t.get(Ifd::Image, 0x010F).and_then(|v| v.bytes()).map(super::super::exiftags::ascii).as_deref(),
            Some("Cam1")
        );
        assert_eq!(f.xmp.len(), 1);
    }

    #[test]
    fn tiff_file_is_its_own_exif_block() {
        let file = exif_block();
        let f = read(&mut Cursor::new(&file), Format::Tiff, file.len() as u64);
        let t = f.tiff.unwrap();
        assert!(t.get(Ifd::Exif, 0x829D).is_some());
    }
}
