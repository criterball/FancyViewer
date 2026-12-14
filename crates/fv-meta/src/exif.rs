//! Camera facts, orientation and the embedded thumbnail, from our own EXIF reader (`info`).

use crate::info::container::{self, Found};
use crate::info::exiftags::ascii;
use crate::info::tiff::{Ifd, Val};
use crate::{ExifInfo, parse_exif_datetime, parse_offset};
use fv_scan::Format;
use std::fs::File;
use std::io::{Seek, SeekFrom};

fn found(file: &mut File, format: Format) -> Found {
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if file.seek(SeekFrom::Start(0)).is_err() {
        return Found::default();
    }
    container::read(file, format, len)
}

/// Make, model, software and the three EXIF dates (with their offsets). `None` when there is no EXIF.
pub fn read(file: &mut File, format: Format) -> Option<ExifInfo> {
    let t = found(file, format).tiff?;
    let text = |ifd, tag| t.get(ifd, tag).and_then(Val::bytes).map(ascii).filter(|s| !s.is_empty());
    let with_offset = |ifd, dt, off| {
        let mut d = parse_exif_datetime(&text(ifd, dt)?)?;
        d.utc_offset_min = text(Ifd::Exif, off).as_deref().and_then(parse_offset);
        Some(d)
    };
    let info = ExifInfo {
        make: text(Ifd::Image, 0x010F),
        model: text(Ifd::Image, 0x0110),
        software: text(Ifd::Image, 0x0131),
        original: with_offset(Ifd::Exif, 0x9003, 0x9011),
        digitized: with_offset(Ifd::Exif, 0x9004, 0x9012),
        modify: with_offset(Ifd::Image, 0x0132, 0x9010),
    };
    (info != ExifInfo::default()).then_some(info)
}

/// EXIF orientation (1–8) and the embedded JPEG thumbnail (IFD1), if any.
/// Used for thumbnails of formats we cannot decode ourselves (RAW, HEIC).
pub fn orientation_and_thumbnail(file: &mut File, format: Format) -> (Option<u16>, Option<Vec<u8>>) {
    let f = found(file, format);
    let Some(t) = &f.tiff else { return (None, None) };
    let orientation = t
        .get(Ifd::Image, 0x0112)
        .and_then(Val::first_u32)
        .and_then(|v| u16::try_from(v).ok())
        .filter(|v| (1..=8).contains(v));
    let thumb = (|| {
        let off = t.get(Ifd::Thumbnail, 0x0201).and_then(Val::first_u32)? as usize;
        let len = t.get(Ifd::Thumbnail, 0x0202).and_then(Val::first_u32)? as usize;
        let data = f.exif_block.as_ref()?.get(off..off.checked_add(len)?)?;
        data.starts_with(&[0xFF, 0xD8]).then(|| data.to_vec())
    })();
    (orientation, thumb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::info::tiff::tests::build;

    /// A JPEG whose EXIF has camera facts, a date with offset, orientation 6 and a tiny embedded thumbnail.
    #[test]
    fn facts_orientation_and_thumbnail_from_a_jpeg() {
        let thumb = [0xFF, 0xD8, 0xFF, 0xD9];
        // The thumbnail bytes go right after the TIFF block; its offset is computed below.
        let mk = |thumb_at: u32| {
            build(
                true,
                &[
                    (
                        Ifd::Image,
                        vec![
                            (0x010F, 2, 4, b"Cam\0".to_vec()),
                            (0x0112, 3, 1, 6u16.to_le_bytes().to_vec()),
                            (crate::info::tiff::EXIF_POINTER, 4, 1, vec![0; 4]),
                        ],
                    ),
                    (
                        Ifd::Exif,
                        vec![(0x9003, 2, 20, b"2019:07:01 08:09:10\0".to_vec()), (0x9011, 2, 7, b"+02:00\0".to_vec())],
                    ),
                    (
                        Ifd::Thumbnail,
                        vec![
                            (0x0201, 4, 1, thumb_at.to_le_bytes().to_vec()),
                            (0x0202, 4, 1, 4u32.to_le_bytes().to_vec()),
                        ],
                    ),
                ],
            )
        };
        let len = mk(0).len() as u32;
        let mut block = mk(len);
        block.extend(thumb);
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend(((block.len() + 8) as u16).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(&block);
        jpeg.extend([0xFF, 0xDA, 0, 2, 0xFF, 0xD9]);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.jpg");
        std::fs::write(&p, &jpeg).unwrap();
        let e = read(&mut File::open(&p).unwrap(), Format::Jpeg).unwrap();
        assert_eq!(e.make.as_deref(), Some("Cam"));
        let o = e.original.unwrap();
        assert_eq!(
            (o.year, o.month, o.day, o.time, o.utc_offset_min),
            (2019, Some(7), Some(1), Some((8, 9, 10)), Some(120))
        );
        let (orientation, t) = orientation_and_thumbnail(&mut File::open(&p).unwrap(), Format::Jpeg);
        assert_eq!(orientation, Some(6));
        assert_eq!(t.as_deref(), Some(&thumb[..]));
    }
}
