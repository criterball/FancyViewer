//! Our own metadata reader (fv-meta `info`) checked against ExifTool: ExifTool writes a full set of tags into
//! test pictures, then our reader must find the same values. Also lists every EXIF tag ExifTool sees that we
//! do not, so gaps show up. Skipped when ExifTool is not installed (scripts/fetch_exiftool.sh).

use fv_meta::info::{Info, read_info};
use std::path::Path;
use std::process::Command;

fn exiftool() -> Option<std::path::PathBuf> {
    fv_app::exiftool::path().ok()
}

fn write_tags(et: &Path, file: &Path) {
    let args = [
        "-overwrite_original",
        "-Make=TestCam",
        "-Model=TestCam TC-1",
        "-Software=FancyViewer test",
        "-Artist=A. Person",
        "-Copyright=(c) A. Person",
        "-ImageDescription=A bridge over a river",
        "-Orientation#=6",
        "-DateTimeOriginal=2021:06:15 10:20:30",
        "-CreateDate=2021:06:15 10:20:30",
        "-OffsetTimeOriginal=+02:00",
        "-ExposureTime=1/250",
        "-FNumber=4",
        "-ISO=200",
        "-FocalLength=50",
        "-FocalLengthIn35mmFormat=75",
        "-ExposureCompensation=0.7",
        "-EXIF:Flash#=25",
        "-ExposureProgram#=3",
        "-MeteringMode#=5",
        "-WhiteBalance#=1",
        "-ColorSpace#=1",
        "-LensMake=TestLens",
        "-LensModel=Zoom 24-70mm",
        "-LensInfo=24 70 2.8 2.8",
        "-UserComment=user text",
        "-XPTitle=XP title",
        "-GPSLatitude=45.764",
        "-GPSLatitudeRef=N",
        "-GPSLongitude=4.836",
        "-GPSLongitudeRef=W",
        "-GPSAltitude=170.5",
        "-GPSAltitudeRef#=0",
        "-XMP-dc:Title=Bridge",
        "-XMP-dc:Subject=bridge",
        "-XMP-dc:Subject=river",
        "-XMP-dc:Creator=A. Person",
        "-XMP-xmp:Rating=4",
        "-XMP-photoshop:City=Lyon",
    ];
    let out = Command::new(et).args(args).arg(file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn write_iptc_and_comment(et: &Path, file: &Path) {
    let args = [
        "-overwrite_original",
        "-IPTC:Keywords=bridge",
        "-IPTC:Keywords=river",
        "-IPTC:Caption-Abstract=A bridge",
        "-Comment=hello comment",
    ];
    let out = Command::new(et).args(args).arg(file).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn tag<'a>(i: &'a Info, group: &str, name: &str) -> &'a str {
    i.tags.iter().find(|t| t.group == group && t.name == name).map(|t| t.value.as_str()).unwrap_or_else(|| {
        panic!(
            "{group}:{name} missing; have: {:?}",
            i.tags.iter().map(|t| format!("{}:{}", t.group, t.name)).collect::<Vec<_>>()
        )
    })
}

/// The EXIF tag ids ExifTool finds (IFD0, ExifIFD, GPS), as (group, id).
fn exiftool_ids(et: &Path, file: &Path) -> Vec<(String, u16)> {
    let out = Command::new(et)
        .args(["-j", "-G1", "-H", "-a", "-IFD0:all", "-ExifIFD:all", "-GPS:all"])
        .arg(file)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut ids = Vec::new();
    for (k, val) in v[0].as_object().unwrap() {
        let Some((group, _)) = k.split_once(':') else { continue };
        if let Some(id) = val
            .get("id")
            .and_then(|x| x.as_str())
            .and_then(|x| u16::from_str_radix(x.trim_start_matches("0x"), 16).ok())
        {
            ids.push((group.to_string(), id));
        }
    }
    ids
}

fn check_exif(i: &Info, what: &str) {
    assert_eq!(tag(i, "Image", "Make"), "TestCam", "{what}");
    assert_eq!(tag(i, "Image", "Model"), "TestCam TC-1", "{what}");
    assert_eq!(tag(i, "Image", "Orientation"), "Turned 90° right", "{what}");
    assert_eq!(tag(i, "Image", "Artist"), "A. Person", "{what}");
    assert_eq!(tag(i, "Exif", "DateTimeOriginal"), "2021-06-15 10:20:30", "{what}");
    assert_eq!(tag(i, "Exif", "OffsetTimeOriginal"), "+02:00", "{what}");
    assert_eq!(tag(i, "Exif", "ExposureTime"), "1/250 s", "{what}");
    assert_eq!(tag(i, "Exif", "FNumber"), "f/4.0", "{what}");
    assert_eq!(tag(i, "Exif", "ISO"), "200", "{what}");
    assert_eq!(tag(i, "Exif", "FocalLength"), "50 mm", "{what}");
    assert_eq!(tag(i, "Exif", "FocalLengthIn35mmFilm"), "75 mm", "{what}");
    assert_eq!(tag(i, "Exif", "ExposureBiasValue"), "+0.7 EV", "{what}");
    assert_eq!(tag(i, "Exif", "Flash"), "Auto, fired", "{what}");
    assert_eq!(tag(i, "Exif", "ExposureProgram"), "Aperture priority", "{what}");
    assert_eq!(tag(i, "Exif", "MeteringMode"), "Multi-segment", "{what}");
    assert_eq!(tag(i, "Exif", "WhiteBalance"), "Manual", "{what}");
    assert_eq!(tag(i, "Exif", "LensModel"), "Zoom 24-70mm", "{what}");
    assert_eq!(tag(i, "Exif", "LensSpecification"), "24–70 mm f/2.8", "{what}");
    assert_eq!(tag(i, "Exif", "UserComment"), "user text", "{what}");
    assert_eq!(tag(i, "Image", "XPTitle"), "XP title", "{what}");
    assert_eq!(tag(i, "GPS", "GPSAltitude"), "170.5 m", "{what}");
    let (lat, lon) = i.gps.expect("position");
    assert!((lat - 45.764).abs() < 1e-6 && (lon + 4.836).abs() < 1e-6, "{what}: {lat},{lon}");
}

fn check_xmp(i: &Info, what: &str) {
    assert_eq!(tag(i, "XMP-dc", "Title"), "Bridge", "{what}");
    assert_eq!(tag(i, "XMP-dc", "Subject"), "bridge; river", "{what}");
    assert_eq!(tag(i, "XMP-dc", "Creator"), "A. Person", "{what}");
    assert_eq!(tag(i, "XMP-xmp", "Rating"), "4", "{what}");
    assert_eq!(tag(i, "XMP-photoshop", "City"), "Lyon", "{what}");
}

/// Every EXIF tag ExifTool sees must be read by us too (or be one we hide on purpose).
fn same_coverage(et: &Path, file: &Path, i: &Info, what: &str) {
    let hidden = [0x0111, 0x0117, 0x0201, 0x0202, 0x8769, 0x8825, 0xA005, 0x927C, 0x8773, 0x02BC, 0x83BB];
    let mut missing = Vec::new();
    for (group, id) in exiftool_ids(et, file) {
        if hidden.contains(&id) {
            continue;
        }
        let ours = match group.as_str() {
            "IFD0" => "Image",
            "ExifIFD" => "Exif",
            "GPS" => "GPS",
            _ => continue,
        };
        let ifd = match ours {
            "GPS" => fv_meta::info::tiff::Ifd::Gps,
            "Exif" => fv_meta::info::tiff::Ifd::Exif,
            _ => fv_meta::info::tiff::Ifd::Image,
        };
        let name = fv_meta::info::exiftags::name(ifd, id);
        if !i.tags.iter().any(|t| t.group == ours && t.name == name) {
            missing.push(format!("{group} 0x{id:04X} ({name})"));
        }
    }
    assert!(missing.is_empty(), "{what}: ExifTool found tags we did not: {missing:?}");
}

#[test]
fn jpeg_png_and_heic_match_exiftool() {
    let Some(et) = exiftool() else {
        eprintln!("ExifTool not installed: skipped");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let img = image::RgbImage::from_fn(640, 480, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));

    let jpg = d.path().join("t.jpg");
    img.save(&jpg).unwrap();
    write_tags(&et, &jpg);
    write_iptc_and_comment(&et, &jpg);
    let i = read_info(&jpg).unwrap();
    check_exif(&i, "jpeg");
    check_xmp(&i, "jpeg");
    assert_eq!(tag(&i, "IPTC", "Keywords"), "bridge; river");
    assert_eq!(tag(&i, "IPTC", "Caption-Abstract"), "A bridge");
    assert_eq!(tag(&i, "JPEG", "Comment"), "hello comment");
    assert_eq!(tag(&i, "Composite", "ImageSize"), "640 × 480");
    assert_eq!(tag(&i, "JPEG", "EncodingProcess"), "Baseline DCT");
    same_coverage(&et, &jpg, &i, "jpeg");

    let png = d.path().join("t.png");
    img.save(&png).unwrap();
    write_tags(&et, &png);
    let i = read_info(&png).unwrap();
    check_exif(&i, "png");
    check_xmp(&i, "png");
    assert_eq!(tag(&i, "Composite", "ImageSize"), "640 × 480");
    same_coverage(&et, &png, &i, "png");

    // HEIC as an iPhone makes it: converted by macOS itself, which keeps the EXIF.
    if cfg!(target_os = "macos") {
        let heic = d.path().join("t.heic");
        let ok = Command::new("sips")
            .args(["-s", "format", "heic"])
            .arg(&jpg)
            .arg("--out")
            .arg(&heic)
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            let i = read_info(&heic).unwrap();
            assert_eq!(tag(&i, "File", "FileType"), "HEIF");
            assert_eq!(tag(&i, "Image", "Make"), "TestCam", "heic");
            assert_eq!(tag(&i, "Exif", "ExposureTime"), "1/250 s", "heic");
            assert_eq!(tag(&i, "Composite", "ImageSize"), "640 × 480", "heic");
            assert!(i.gps.is_some(), "heic position");
            same_coverage(&et, &heic, &i, "heic");
        } else {
            eprintln!("sips could not make a HEIC: HEIC part skipped");
        }
    }
}

/// Damaged files: thousands of copies of a fully tagged JPEG and HEIC with bytes changed in the metadata
/// area, cut short, or both. The reader must never panic or hang; it may show less.
#[test]
fn damaged_files_never_crash_the_reader() {
    let Some(et) = exiftool() else {
        eprintln!("ExifTool not installed: skipped");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let jpg = d.path().join("t.jpg");
    image::RgbImage::from_pixel(64, 48, image::Rgb([10, 20, 30])).save(&jpg).unwrap();
    write_tags(&et, &jpg);
    write_iptc_and_comment(&et, &jpg);
    let mut samples = vec![("jpg", std::fs::read(&jpg).unwrap())];
    let heic = d.path().join("t.heic");
    if cfg!(target_os = "macos")
        && Command::new("sips")
            .args(["-s", "format", "heic"])
            .arg(&jpg)
            .arg("--out")
            .arg(&heic)
            .output()
            .is_ok_and(|o| o.status.success())
    {
        samples.push(("heic", std::fs::read(&heic).unwrap()));
    }
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let start = std::time::Instant::now();
    for (ext, good) in &samples {
        let area = good.len().min(8192);
        for round in 0..1500 {
            let mut b = good.clone();
            for _ in 0..1 + next() % 8 {
                let at = (next() as usize) % area;
                b[at] = match next() % 3 {
                    0 => next() as u8,
                    1 => 0xFF,
                    _ => 0,
                };
            }
            if round % 3 == 0 {
                b.truncate((next() as usize) % b.len());
            }
            let p = d.path().join(format!("bad.{ext}"));
            std::fs::write(&p, &b).unwrap();
            let _ = read_info(&p);
        }
    }
    assert!(start.elapsed().as_secs() < 60, "reading damaged files took too long: {:?}", start.elapsed());
}
