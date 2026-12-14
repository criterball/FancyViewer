//! Everything we can show about a picture or video, read by our own code: the information panel's
//! "EXIF" summary and "All tags" list.
//!
//! Groups: File (the file itself), JPEG / PNG / WebP / HEIF / GIF / BMP / JFIF (how the picture is stored),
//! Image, Exif, GPS, Interop, Thumbnail (EXIF), XMP-<prefix> (XMP), IPTC, Video and Composite (worked out from
//! the others: the picture size, megapixels, the position in decimal degrees).

pub mod container;
pub mod exiftags;
pub mod iptc;
pub mod tiff;
pub mod xmp;

use fv_scan::Format;
use std::io::Read;
use std::path::Path;
use tiff::{Ifd, Val};

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub group: String,
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub tags: Vec<Tag>,
    /// Signed decimal degrees (south and west negative), if the picture has a position.
    pub gps: Option<(f64, f64)>,
}

impl Info {
    fn push(&mut self, group: &str, name: &str, value: impl Into<String>) {
        let value = value.into();
        if !value.trim().is_empty() {
            self.tags.push(Tag { group: group.into(), name: name.into(), value });
        }
    }

    /// The first tag with this name, in any group.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.tags.iter().find(|t| t.name == name).map(|t| t.value.as_str())
    }
}

fn mime(f: Format) -> &'static str {
    match f {
        Format::Jpeg => "image/jpeg",
        Format::Png => "image/png",
        Format::Gif => "image/gif",
        Format::Bmp => "image/bmp",
        Format::Webp => "image/webp",
        Format::Tiff => "image/tiff",
        Format::Heif => "image/heic",
        Format::Avif => "image/avif",
        Format::Cr3 => "image/x-canon-cr3",
        Format::Mp4 => "video/mp4",
        Format::Mov => "video/quicktime",
        Format::ThreeGp => "video/3gpp",
        _ => "",
    }
}

/// "2004:05:06 14:30:00" → "2004-05-06 14:30:00" (the EXIF date form, made easier to read).
fn nice_date(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 10 && b[..10].is_ascii() && s.is_char_boundary(10) && b[4] == b':' && b[7] == b':' {
        format!("{}-{}-{}{}", &s[0..4], &s[5..7], &s[8..10], &s[10..])
    } else {
        s.to_string()
    }
}

/// Seconds since 1970 as local "YYYY-MM-DD HH:MM:SS".
fn local_time(unix: i64) -> String {
    let t = unix + fv_platform::local_offset_at_min(unix) as i64 * 60;
    utc_text(t)
}

fn utc_text(t: i64) -> String {
    let (y, m, d) = fv_model::civil::civil_from_days(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

pub fn human_size(n: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut x = n as f64;
    let mut u = 0;
    while x >= 1024.0 && u < UNITS.len() - 1 {
        x /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{n} bytes") } else { format!("{} {}", exiftags::num(x, 1), UNITS[u]) }
}

/// An XMP GPS coordinate ("51,30.123N" or "51,30,7.4N") in signed decimal degrees.
fn xmp_coordinate(s: &str) -> Option<f64> {
    let s = s.trim();
    let (body, dir) = s.split_at(s.len().checked_sub(1)?);
    let parts: Vec<f64> = body.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let v = parts.first()? + parts.get(1).unwrap_or(&0.0) / 60.0 + parts.get(2).unwrap_or(&0.0) / 3600.0;
    match dir {
        "N" | "E" => Some(v),
        "S" | "W" => Some(-v),
        _ => None,
    }
}

/// Read everything we can show about `path`.
pub fn read_info(path: &Path) -> std::io::Result<Info> {
    let mut file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    let mut head = [0u8; 512];
    let n = file.read(&mut head)?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let format = fv_scan::sniff(&head[..n], &ext);
    let mut info = Info::default();

    info.push("File", "FileType", format.name().to_uppercase());
    info.push("File", "MIMEType", mime(format));
    info.push("File", "FileSize", human_size(meta.len()));
    if let Ok(t) = meta.modified() {
        info.push("File", "FileModifyDate", local_time(fv_model::civil::system_to_unix(t)));
    }
    if let Ok(t) = meta.created() {
        info.push("File", "FileCreateDate", local_time(fv_model::civil::system_to_unix(t)));
    }

    let mut found = container::read(&mut file, format, meta.len());
    for (g, n, v) in std::mem::take(&mut found.props) {
        info.push(&g, &n, v);
    }
    if let Some((w, h)) = found.size {
        info.push("File", "ImageWidth", w.to_string());
        info.push("File", "ImageHeight", h.to_string());
    }
    if let Some(c) = &found.comment {
        info.push("JPEG", "Comment", c.clone());
    }

    let mut exif_size = None;
    if let Some(t) = &found.tiff {
        for e in &t.entries {
            if exiftags::hidden(e.ifd, e.tag) {
                continue;
            }
            let mut v = exiftags::value(t, e.ifd, e.tag, &e.val);
            if matches!((e.ifd, e.tag), (Ifd::Image, 0x0132) | (Ifd::Exif, 0x9003 | 0x9004) | (Ifd::Gps, 0x1D)) {
                v = nice_date(&v);
            }
            info.push(exiftags::group_name(e.ifd), &exiftags::name(e.ifd, e.tag), v);
        }
        info.gps = exiftags::gps_position(t);
        let dim = |tag| t.get(Ifd::Exif, tag).and_then(Val::first_u32);
        exif_size = dim(0xA002).zip(dim(0xA003));
        // In TIFF files XMP (tag 700) and IPTC (tag 33723) are stored as TIFF tags.
        if let Some(x) = t.get(Ifd::Image, 0x02BC).and_then(Val::bytes) {
            found.xmp.push(x.to_vec());
        }
        if found.iim.is_none() {
            found.iim = match t.get(Ifd::Image, 0x83BB) {
                Some(Val::Long(v)) => Some(
                    v.iter().flat_map(|x| if t.little_endian { x.to_le_bytes() } else { x.to_be_bytes() }).collect(),
                ),
                Some(other) => other.bytes().map(<[u8]>::to_vec),
                None => None,
            };
        }
    }
    for packet in &found.xmp {
        for (g, n, v) in xmp::read(packet) {
            info.push(&g, &n, v);
        }
    }
    if let Some(iim) = &found.iim {
        for (n, v) in iptc::read(iim) {
            info.push("IPTC", &n, v);
        }
    }

    if matches!(format, Format::Mp4 | Format::Mov | Format::ThreeGp) {
        if file.rewind().is_ok()
            && let Ok(Some(t)) = crate::qt::mvhd_created_utc(&mut file, meta.len())
        {
            info.push("Video", "CreateDate", format!("{} UTC", utc_text(t)));
        }
        if file.rewind().is_ok()
            && let Ok(Some(s)) = crate::qt::apple_creationdate(&mut file, meta.len())
        {
            info.push("Video", "CreationDate", s);
        }
    }

    // Composite: worked out from the tags above.
    if let Some((w, h)) = found.size.or(exif_size).filter(|&(w, h)| w > 0 && h > 0) {
        info.push("Composite", "ImageSize", format!("{w} × {h}"));
        info.push("Composite", "Megapixels", exiftags::num(w as f64 * h as f64 / 1e6, 1));
    }
    if info.gps.is_none() {
        let lat = info
            .tags
            .iter()
            .find(|t| t.group == "XMP-exif" && t.name == "GPSLatitude")
            .and_then(|t| xmp_coordinate(&t.value));
        let lon = info
            .tags
            .iter()
            .find(|t| t.group == "XMP-exif" && t.name == "GPSLongitude")
            .and_then(|t| xmp_coordinate(&t.value));
        info.gps = lat.zip(lon);
    }
    if let Some((lat, lon)) = info.gps {
        info.push("Composite", "GPSPosition", format!("{}, {}", exiftags::num(lat, 6), exiftags::num(lon, 6)));
    }
    Ok(info)
}

use std::io::Seek;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_helpers() {
        assert_eq!(nice_date("2004:05:06 14:30:00"), "2004-05-06 14:30:00");
        assert_eq!(nice_date("bad"), "bad");
        assert_eq!(nice_date("2004:05:0\u{9b}x"), "2004:05:0\u{9b}x", "damaged text is left alone");
        assert_eq!(xmp_coordinate("45,45.84N"), Some(45.764));
        assert!((xmp_coordinate("4,50,9.6E").unwrap() - 4.836).abs() < 1e-9);
        assert_eq!(xmp_coordinate("1,0S"), Some(-1.0));
        assert_eq!(xmp_coordinate("nonsense"), None);
        assert_eq!(human_size(512), "512 bytes");
        assert_eq!(human_size(2_500_000), "2.4 MB");
        assert_eq!(utc_text(0), "1970-01-01 00:00:00");
    }
}
