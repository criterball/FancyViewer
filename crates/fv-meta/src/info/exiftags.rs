//! Names and readable values for EXIF tags. The names follow the EXIF standard (CIPA DC-008, versions 2.32
//! and 3.0) and TIFF 6.0, with a few made shorter or clearer for people ("ISO" for PhotographicSensitivity).
//! Values are turned into what a photographer expects: "1/250 s", "f/4.0", "50 mm", "+0.7 EV", the flash
//! mode in words, GPS positions in degrees.

use super::tiff::{Ifd, Tiff, Val};

/// Name of a tag in IFD0, IFD1 or the Exif IFD.
fn main_name(tag: u16) -> Option<&'static str> {
    Some(match tag {
        0x00FE => "NewSubfileType",
        0x0100 => "ImageWidth",
        0x0101 => "ImageHeight",
        0x0102 => "BitsPerSample",
        0x0103 => "Compression",
        0x0106 => "PhotometricInterpretation",
        0x010D => "DocumentName",
        0x010E => "ImageDescription",
        0x010F => "Make",
        0x0110 => "Model",
        0x0112 => "Orientation",
        0x0115 => "SamplesPerPixel",
        0x0116 => "RowsPerStrip",
        0x011A => "XResolution",
        0x011B => "YResolution",
        0x011C => "PlanarConfiguration",
        0x0128 => "ResolutionUnit",
        0x0131 => "Software",
        0x0132 => "DateTime",
        0x013B => "Artist",
        0x013C => "HostComputer",
        0x013E => "WhitePoint",
        0x013F => "PrimaryChromaticities",
        0x0211 => "YCbCrCoefficients",
        0x0212 => "YCbCrSubSampling",
        0x0213 => "YCbCrPositioning",
        0x0214 => "ReferenceBlackWhite",
        0x4746 => "Rating",
        0x4749 => "RatingPercent",
        0x8298 => "Copyright",
        0x829A => "ExposureTime",
        0x829D => "FNumber",
        0x8822 => "ExposureProgram",
        0x8824 => "SpectralSensitivity",
        0x8827 => "ISO",
        0x8830 => "SensitivityType",
        0x8831 => "StandardOutputSensitivity",
        0x8832 => "RecommendedExposureIndex",
        0x8833 => "ISOSpeed",
        0x9000 => "ExifVersion",
        0x9003 => "DateTimeOriginal",
        0x9004 => "DateTimeDigitized",
        0x9010 => "OffsetTime",
        0x9011 => "OffsetTimeOriginal",
        0x9012 => "OffsetTimeDigitized",
        0x9101 => "ComponentsConfiguration",
        0x9102 => "CompressedBitsPerPixel",
        0x9201 => "ShutterSpeedValue",
        0x9202 => "ApertureValue",
        0x9203 => "BrightnessValue",
        0x9204 => "ExposureBiasValue",
        0x9205 => "MaxApertureValue",
        0x9206 => "SubjectDistance",
        0x9207 => "MeteringMode",
        0x9208 => "LightSource",
        0x9209 => "Flash",
        0x920A => "FocalLength",
        0x9214 => "SubjectArea",
        0x9286 => "UserComment",
        0x9290 => "SubSecTime",
        0x9291 => "SubSecTimeOriginal",
        0x9292 => "SubSecTimeDigitized",
        0x9400 => "Temperature",
        0x9401 => "Humidity",
        0x9402 => "Pressure",
        0x9403 => "WaterDepth",
        0x9404 => "Acceleration",
        0x9405 => "CameraElevationAngle",
        0x9C9B => "XPTitle",
        0x9C9C => "XPComment",
        0x9C9D => "XPAuthor",
        0x9C9E => "XPKeywords",
        0x9C9F => "XPSubject",
        0xA000 => "FlashpixVersion",
        0xA001 => "ColorSpace",
        0xA002 => "PixelXDimension",
        0xA003 => "PixelYDimension",
        0xA004 => "RelatedSoundFile",
        0xA20B => "FlashEnergy",
        0xA20E => "FocalPlaneXResolution",
        0xA20F => "FocalPlaneYResolution",
        0xA210 => "FocalPlaneResolutionUnit",
        0xA214 => "SubjectLocation",
        0xA215 => "ExposureIndex",
        0xA217 => "SensingMethod",
        0xA300 => "FileSource",
        0xA301 => "SceneType",
        0xA401 => "CustomRendered",
        0xA402 => "ExposureMode",
        0xA403 => "WhiteBalance",
        0xA404 => "DigitalZoomRatio",
        0xA405 => "FocalLengthIn35mmFilm",
        0xA406 => "SceneCaptureType",
        0xA407 => "GainControl",
        0xA408 => "Contrast",
        0xA409 => "Saturation",
        0xA40A => "Sharpness",
        0xA40C => "SubjectDistanceRange",
        0xA420 => "ImageUniqueID",
        0xA430 => "CameraOwnerName",
        0xA431 => "BodySerialNumber",
        0xA432 => "LensSpecification",
        0xA433 => "LensMake",
        0xA434 => "LensModel",
        0xA435 => "LensSerialNumber",
        0xA460 => "CompositeImage",
        0xA500 => "Gamma",
        0xC612 => "DNGVersion",
        0xC614 => "UniqueCameraModel",
        _ => return None,
    })
}

fn gps_name(tag: u16) -> Option<&'static str> {
    Some(match tag {
        0x00 => "GPSVersionID",
        0x01 => "GPSLatitudeRef",
        0x02 => "GPSLatitude",
        0x03 => "GPSLongitudeRef",
        0x04 => "GPSLongitude",
        0x05 => "GPSAltitudeRef",
        0x06 => "GPSAltitude",
        0x07 => "GPSTimeStamp",
        0x08 => "GPSSatellites",
        0x09 => "GPSStatus",
        0x0A => "GPSMeasureMode",
        0x0B => "GPSDOP",
        0x0C => "GPSSpeedRef",
        0x0D => "GPSSpeed",
        0x0E => "GPSTrackRef",
        0x0F => "GPSTrack",
        0x10 => "GPSImgDirectionRef",
        0x11 => "GPSImgDirection",
        0x12 => "GPSMapDatum",
        0x13 => "GPSDestLatitudeRef",
        0x14 => "GPSDestLatitude",
        0x15 => "GPSDestLongitudeRef",
        0x16 => "GPSDestLongitude",
        0x17 => "GPSDestBearingRef",
        0x18 => "GPSDestBearing",
        0x19 => "GPSDestDistanceRef",
        0x1A => "GPSDestDistance",
        0x1B => "GPSProcessingMethod",
        0x1C => "GPSAreaInformation",
        0x1D => "GPSDateStamp",
        0x1E => "GPSDifferential",
        0x1F => "GPSHPositioningError",
        _ => return None,
    })
}

/// Tags that only say where other data is in the file (strips, the thumbnail, binary blocks): not shown.
const HIDDEN: &[u16] = &[
    0x0111, 0x0117, 0x0144, 0x0145, 0x0201, 0x0202, 0x014A, 0x02BC, 0x83BB, 0x8649, 0x8773, 0x927C, 0xA005, 0xC634,
    0x8828, 0xA20C, 0xA302, 0xA40B, 0x012D,
];

pub fn group_name(ifd: Ifd) -> &'static str {
    match ifd {
        Ifd::Image => "Image",
        Ifd::Thumbnail => "Thumbnail",
        Ifd::Exif => "Exif",
        Ifd::Gps => "GPS",
        Ifd::Interop => "Interop",
    }
}

/// The tag's name, or `Tag 0x…` for one we do not know.
pub fn name(ifd: Ifd, tag: u16) -> String {
    let known = match ifd {
        Ifd::Gps => gps_name(tag),
        Ifd::Interop => match tag {
            0x0001 => Some("InteropIndex"),
            0x0002 => Some("InteropVersion"),
            _ => None,
        },
        _ => main_name(tag),
    };
    known.map(str::to_string).unwrap_or_else(|| format!("Tag 0x{tag:04X}"))
}

pub fn hidden(ifd: Ifd, tag: u16) -> bool {
    ifd != Ifd::Gps && HIDDEN.contains(&tag)
}

/// Text from an ASCII value: up to the first NUL, trimmed.
pub fn ascii(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    let s = &b[..end];
    match std::str::from_utf8(s) {
        Ok(t) => t.trim().to_string(),
        // Older cameras write Latin-1.
        Err(_) => s.iter().map(|&c| c as char).collect::<String>().trim().to_string(),
    }
}

/// UCS-2 text (the XP* tags are always little-endian; UserComment "UNICODE" follows the file).
fn ucs2(b: &[u8], le: bool) -> String {
    let units: Vec<u16> =
        b.as_chunks::<2>().0.iter().map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) }).collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end]).trim().to_string()
}

/// A number with at most `dp` decimals and no trailing zeros ("4", "2.8", "0.33").
pub fn num(x: f64, dp: usize) -> String {
    let s = format!("{x:.dp$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

pub fn exposure_time(t: f64) -> String {
    if t <= 0.0 {
        return "0 s".into();
    }
    if t < 0.25 { format!("1/{} s", num(1.0 / t, 0)) } else { format!("{} s", num(t, 1)) }
}

fn f_number(f: f64) -> String {
    format!("f/{f:.1}")
}

fn version(b: &[u8]) -> String {
    // "0232" -> "2.32", "0100" -> "1.0"
    let s = ascii(b);
    if s.len() == 4 && s.bytes().all(|c| c.is_ascii_digit()) {
        let major = s[..2].trim_start_matches('0');
        let minor = s[2..].trim_end_matches('0');
        format!("{}.{}", if major.is_empty() { "0" } else { major }, if minor.is_empty() { "0" } else { minor })
    } else {
        s
    }
}

fn flash(v: u32) -> String {
    if v & 0x20 != 0 {
        return "No flash function".into();
    }
    let fired = v & 1 != 0;
    let mut parts = vec![
        match (v >> 3) & 3 {
            1 => {
                if fired {
                    "On, fired"
                } else {
                    "On, did not fire"
                }
            }
            2 => "Off, did not fire",
            3 => {
                if fired {
                    "Auto, fired"
                } else {
                    "Auto, did not fire"
                }
            }
            _ => {
                if fired {
                    "Fired"
                } else {
                    "No flash"
                }
            }
        }
        .to_string(),
    ];
    match (v >> 1) & 3 {
        2 => parts.push("return not detected".into()),
        3 => parts.push("return detected".into()),
        _ => {}
    }
    if v & 0x40 != 0 {
        parts.push("red-eye reduction".into());
    }
    parts.join(", ")
}

/// Words for the enumerations of the standard.
fn enum_text(ifd: Ifd, tag: u16, v: u32) -> Option<&'static str> {
    if ifd == Ifd::Gps {
        return None;
    }
    Some(match (tag, v) {
        (0x0112, 1) => "Normal",
        (0x0112, 2) => "Mirrored left-right",
        (0x0112, 3) => "Turned 180°",
        (0x0112, 4) => "Mirrored upside down",
        (0x0112, 5) => "Mirrored, turned 90° left",
        (0x0112, 6) => "Turned 90° right",
        (0x0112, 7) => "Mirrored, turned 90° right",
        (0x0112, 8) => "Turned 90° left",
        (0x0103, 1) => "Uncompressed",
        (0x0103, 5) => "LZW",
        (0x0103, 6 | 7) => "JPEG",
        (0x0103, 8 | 32946) => "Deflate",
        (0x0103, 32773) => "PackBits",
        (0x0128 | 0xA210, 1) => "None",
        (0x0128 | 0xA210, 2) => "inches",
        (0x0128 | 0xA210, 3) => "cm",
        (0x0213, 1) => "Centred",
        (0x0213, 2) => "Co-sited",
        (0x8822, 0) => "Not defined",
        (0x8822, 1) => "Manual",
        (0x8822, 2) => "Program AE",
        (0x8822, 3) => "Aperture priority",
        (0x8822, 4) => "Shutter speed priority",
        (0x8822, 5) => "Creative (slow speed)",
        (0x8822, 6) => "Action (high speed)",
        (0x8822, 7) => "Portrait",
        (0x8822, 8) => "Landscape",
        (0x9207, 0) => "Unknown",
        (0x9207, 1) => "Average",
        (0x9207, 2) => "Centre-weighted average",
        (0x9207, 3) => "Spot",
        (0x9207, 4) => "Multi-spot",
        (0x9207, 5) => "Multi-segment",
        (0x9207, 6) => "Partial",
        (0x9207, 255) => "Other",
        (0x9208, 0) => "Unknown",
        (0x9208, 1) => "Daylight",
        (0x9208, 2) => "Fluorescent",
        (0x9208, 3) => "Tungsten",
        (0x9208, 4) => "Flash",
        (0x9208, 9) => "Fine weather",
        (0x9208, 10) => "Cloudy",
        (0x9208, 11) => "Shade",
        (0x9208, 12..=16) => "Fluorescent",
        (0x9208, 17..=22) => "Standard light",
        (0x9208, 24) => "ISO studio tungsten",
        (0x9208, 255) => "Other",
        (0xA001, 1) => "sRGB",
        (0xA001, 2) => "Adobe RGB",
        (0xA001, 0xFFFF) => "Uncalibrated",
        (0xA217, 1) => "Not defined",
        (0xA217, 2) => "One-chip colour area",
        (0xA217, 3) => "Two-chip colour area",
        (0xA217, 4) => "Three-chip colour area",
        (0xA217, 5) => "Colour sequential area",
        (0xA217, 7) => "Trilinear",
        (0xA217, 8) => "Colour sequential linear",
        (0xA300, 1) => "Film scanner",
        (0xA300, 2) => "Reflection print scanner",
        (0xA300, 3) => "Digital camera",
        (0xA301, 1) => "Directly photographed",
        (0xA401, 0) => "Normal",
        (0xA401, 1) => "Custom",
        (0xA401, 2) => "HDR (no original saved)",
        (0xA401, 3) => "HDR (original saved)",
        (0xA401, 6) => "Panorama",
        (0xA401, 7) => "Portrait HDR",
        (0xA401, 8) => "Portrait",
        (0xA402, 0) => "Auto",
        (0xA402, 1) => "Manual",
        (0xA402, 2) => "Auto bracket",
        (0xA403, 0) => "Auto",
        (0xA403, 1) => "Manual",
        (0xA406, 0) => "Standard",
        (0xA406, 1) => "Landscape",
        (0xA406, 2) => "Portrait",
        (0xA406, 3) => "Night",
        (0xA406, 4) => "Other",
        (0xA407, 0) => "None",
        (0xA407, 1) => "Low gain up",
        (0xA407, 2) => "High gain up",
        (0xA407, 3) => "Low gain down",
        (0xA407, 4) => "High gain down",
        (0xA408 | 0xA40A, 0) => "Normal",
        (0xA408 | 0xA40A, 1) => "Soft",
        (0xA408 | 0xA40A, 2) => "Hard",
        (0xA409, 0) => "Normal",
        (0xA409, 1) => "Low",
        (0xA409, 2) => "High",
        (0xA40C, 0) => "Unknown",
        (0xA40C, 1) => "Macro",
        (0xA40C, 2) => "Close",
        (0xA40C, 3) => "Distant",
        (0x8830, 1) => "Standard output sensitivity",
        (0x8830, 2) => "Recommended exposure index",
        (0x8830, 3) => "ISO speed",
        (0xA460, 1) => "Not a composite image",
        (0xA460, 2) => "Composite image",
        (0xA460, 3) => "Composite image captured while shooting",
        _ => return None,
    })
}

/// A GPS position value (degrees, minutes, seconds) in decimal degrees.
pub fn dms(v: &Val) -> Option<f64> {
    let f = v.floats();
    let (d, m, s) = (*f.first()?, f.get(1).copied().unwrap_or(0.0), f.get(2).copied().unwrap_or(0.0));
    Some(d + m / 60.0 + s / 3600.0)
}

/// Signed latitude and longitude from the GPS IFD (south and west negative).
pub fn gps_position(t: &Tiff) -> Option<(f64, f64)> {
    let r = |tag| t.get(Ifd::Gps, tag).and_then(Val::bytes).map(ascii).unwrap_or_default();
    let mut lat = dms(t.get(Ifd::Gps, 0x02)?)?;
    let mut lon = dms(t.get(Ifd::Gps, 0x04)?)?;
    if r(0x01).eq_ignore_ascii_case("S") {
        lat = -lat;
    }
    if r(0x03).eq_ignore_ascii_case("W") {
        lon = -lon;
    }
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

fn plain(v: &Val) -> String {
    match v {
        Val::Ascii(b) => ascii(b),
        Val::Byte(b) | Val::Undefined(b) => {
            if b.len() > 32 {
                String::new() // a binary block: not shown
            } else if !b.is_empty()
                && b.iter().all(|&c| c == 0 || (0x20..0x7F).contains(&c))
                && b.iter().any(|&c| c != 0)
            {
                ascii(b)
            } else {
                b.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ")
            }
        }
        Val::Rational(r) => r
            .iter()
            .map(|&(n, d)| if d == 0 { "undefined".into() } else { num(n as f64 / d as f64, 4) })
            .collect::<Vec<_>>()
            .join(" "),
        Val::SRational(r) => r
            .iter()
            .map(|&(n, d)| if d == 0 { "undefined".into() } else { num(n as f64 / d as f64, 4) })
            .collect::<Vec<_>>()
            .join(" "),
        other => {
            let f = other.floats();
            if f.len() > 16 { String::new() } else { f.iter().map(|&x| num(x, 4)).collect::<Vec<_>>().join(" ") }
        }
    }
}

/// The readable value of one entry; empty = nothing worth showing.
pub fn value(t: &Tiff, ifd: Ifd, tag: u16, v: &Val) -> String {
    let f = v.first_f64();
    if ifd == Ifd::Gps {
        return match tag {
            0x00 => v.floats().iter().map(|x| num(*x, 0)).collect::<Vec<_>>().join("."),
            0x02 | 0x04 | 0x14 | 0x16 => dms(v).map(|x| format!("{}°", num(x, 6))).unwrap_or_default(),
            0x05 => match v.first_u32() {
                Some(0) => "Above sea level".into(),
                Some(1) => "Below sea level".into(),
                _ => plain(v),
            },
            0x06 => f.map(|x| format!("{} m", num(x, 1))).unwrap_or_default(),
            0x07 => {
                let p = v.floats();
                if p.len() == 3 {
                    format!("{:02}:{:02}:{:02}", p[0] as u32, p[1] as u32, num(p[2], 2))
                } else {
                    plain(v)
                }
            }
            0x0C | 0x19 => match plain(v).as_str() {
                "K" => "km/h".into(),
                "M" => "mph".into(),
                "N" => "knots".into(),
                other => other.into(),
            },
            0x0E | 0x10 | 0x17 => match plain(v).as_str() {
                "T" => "True north".into(),
                "M" => "Magnetic north".into(),
                other => other.into(),
            },
            0x0F | 0x11 | 0x18 => f.map(|x| format!("{}°", num(x, 2))).unwrap_or_default(),
            0x1B | 0x1C => user_comment(v, t.little_endian),
            0x1E => match v.first_u32() {
                Some(0) => "No correction".into(),
                Some(1) => "Differential correction".into(),
                _ => plain(v),
            },
            0x1F => f.map(|x| format!("{} m", num(x, 1))).unwrap_or_default(),
            _ => plain(v),
        };
    }
    if let Some(e) = v.first_u32().filter(|_| !matches!(v, Val::Ascii(_))).and_then(|x| enum_text(ifd, tag, x)) {
        return e.into();
    }
    match tag {
        0x829A => f.map(exposure_time).unwrap_or_default(),
        0x829D => f.filter(|&x| x > 0.0).map(f_number).unwrap_or_default(),
        // APEX values (the standard's logarithmic scale): aperture = 2^(v/2), shutter = 2^-v.
        0x9202 | 0x9205 => f.map(|x| f_number(2f64.powf(x / 2.0))).unwrap_or_default(),
        0x9201 => f.map(|x| exposure_time(2f64.powf(-x))).unwrap_or_default(),
        0x9204 => f
            .map(|x| {
                if x.abs() < 0.005 {
                    "0 EV".into()
                } else {
                    format!("{}{} EV", if x > 0.0 { "+" } else { "" }, num(x, 2))
                }
            })
            .unwrap_or_default(),
        0x920A => f.map(|x| format!("{} mm", num(x, 1))).unwrap_or_default(),
        0xA405 => f.map(|x| format!("{} mm", num(x, 0))).unwrap_or_default(),
        0x9206 => f
            .map(|x| {
                if x == 0.0 {
                    "Unknown".into()
                } else if x.is_infinite() || x > 1e8 {
                    "Infinity".into()
                } else {
                    format!("{} m", num(x, 2))
                }
            })
            .unwrap_or_default(),
        0x9209 => v.first_u32().map(flash).unwrap_or_default(),
        0x9000 | 0xA000 | 0x0002 => v.bytes().map(version).unwrap_or_default(),
        0x9101 => v
            .bytes()
            .map(|b| {
                b.iter()
                    .map(|c| match c {
                        1 => "Y",
                        2 => "Cb",
                        3 => "Cr",
                        4 => "R",
                        5 => "G",
                        6 => "B",
                        _ => "-",
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        0x9286 => user_comment(v, t.little_endian),
        0x9C9B..=0x9C9F => v.bytes().map(|b| ucs2(b, true)).unwrap_or_default(),
        0xA432 => {
            let p = v.floats();
            if p.len() == 4 {
                let fl = if p[0] == p[1] {
                    format!("{} mm", num(p[0], 1))
                } else {
                    format!("{}–{} mm", num(p[0], 1), num(p[1], 1))
                };
                let ap = if p[2] == 0.0 {
                    String::new()
                } else if p[2] == p[3] || p[3] == 0.0 {
                    format!(" f/{}", num(p[2], 1))
                } else {
                    format!(" f/{}–{}", num(p[2], 1), num(p[3], 1))
                };
                fl + &ap
            } else {
                plain(v)
            }
        }
        0x011A | 0x011B => f.map(|x| num(x, 2)).unwrap_or_default(),
        0xA404 => f.map(|x| if x == 0.0 { "Not used".into() } else { num(x, 2) }).unwrap_or_default(),
        0x9400 => f.map(|x| format!("{} °C", num(x, 1))).unwrap_or_default(),
        0x9401 => f.map(|x| format!("{} %", num(x, 1))).unwrap_or_default(),
        0x9402 => f.map(|x| format!("{} hPa", num(x, 1))).unwrap_or_default(),
        0x9403 => f.map(|x| format!("{} m", num(x, 2))).unwrap_or_default(),
        0x9405 => f.map(|x| format!("{}°", num(x, 1))).unwrap_or_default(),
        0xC612 => v.floats().iter().map(|x| num(*x, 0)).collect::<Vec<_>>().join("."),
        _ => plain(v),
    }
}

/// UserComment and the GPS text tags: 8 bytes naming the character code, then the text.
fn user_comment(v: &Val, le: bool) -> String {
    let Some(b) = v.bytes() else { return plain(v) };
    if b.len() < 8 {
        return ascii(b);
    }
    let (code, text) = b.split_at(8);
    let s = match code {
        b"UNICODE\0" => {
            // Some cameras ignore the file's byte order: take the one that gives fewer odd characters.
            let a = ucs2(text, le);
            let o = ucs2(text, !le);
            let odd = |s: &str| s.chars().filter(|c| !c.is_ascii()).count();
            if odd(&o) < odd(&a) { o } else { a }
        }
        b"JIS\0\0\0\0\0" => String::from_utf8_lossy(text).into_owned(),
        _ => ascii(text),
    };
    s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_values() {
        assert_eq!(exposure_time(1.0 / 250.0), "1/250 s");
        assert_eq!(exposure_time(0.5), "0.5 s");
        assert_eq!(exposure_time(2.0), "2 s");
        assert_eq!(flash(0x00), "No flash");
        assert_eq!(flash(0x01), "Fired");
        assert_eq!(flash(0x19), "Auto, fired");
        assert_eq!(flash(0x10), "Off, did not fire");
        assert_eq!(flash(0x4F), "On, fired, return detected, red-eye reduction");
        assert_eq!(flash(0x20), "No flash function");
        assert_eq!(version(b"0232"), "2.32");
        assert_eq!(version(b"0100"), "1.0");
        assert_eq!(num(2.80, 2), "2.8");
        assert_eq!(num(4.0, 1), "4");
        assert_eq!(ucs2(&[b'H', 0, b'i', 0, 0, 0], true), "Hi");
        let uc = Val::Undefined([b"ASCII\0\0\0".as_slice(), b"hello   "].concat());
        assert_eq!(user_comment(&uc, true), "hello");
        assert_eq!(user_comment(&Val::Undefined(vec![0; 16]), true), "");
    }
}
