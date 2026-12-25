//! Pictures for showing on screen: any format the codec library reads, upright, as 8-bit RGBA,
//! shrunk to a longest side. Used for thumbnails and the viewer of formats the small decoders
//! in `fv-thumb` do not read (JPEG XL, JPEG 2000, AVIF, TGA, EXR, DICOM, plain TIFF scans …).

use crate::{ChannelLayout, Format, Image, MAX_PIXELS, SampleType, cc};

/// Width and height from the header, without decoding the pixels.
pub fn probe_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"8BPS") {
        return craft_psd::Header::from_bytes(bytes).ok().map(|h| (h.width, h.height));
    }
    cc::probe_size(bytes).ok()
}

/// A Photoshop PSD / PSB file: its flattened (merged) picture. A small view is read from every
/// few rows when the file allows that, which is much quicker for a thumbnail of a big file.
pub fn decode_psd(bytes: &[u8], max_side: u32) -> Result<image::RgbaImage, String> {
    let bad = |e: craft_psd::PsdError| format!("Could not read the Photoshop file: {e}");
    let psd = craft_psd::PsdFile::from_bytes(bytes).map_err(bad)?;
    let (w, h) = (psd.header.width, psd.header.height);
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(format!("This picture is too large to show ({w} × {h})."));
    }
    if w.max(h) > max_side.saturating_mul(2)
        && let Ok(Some(p)) = psd.merged_preview(max_side)
        && let Some(img) = image::RgbaImage::from_raw(p.width, p.height, p.rgba)
    {
        return Ok(shrink(img, max_side));
    }
    let c = psd.composite_rgba8().map_err(bad)?;
    let img = image::RgbaImage::from_raw(c.width, c.height, c.data).ok_or("bad buffer")?;
    Ok(shrink(img, max_side))
}

/// An SVG (or SVGZ) drawing, drawn at its own size (small icons at least 512 pixels across,
/// since a drawing has no pixels of its own), never past `max_side`.
pub fn decode_svg(bytes: &[u8], max_side: u32) -> Result<image::RgbaImage, String> {
    use craft_svg::tree::{self, draw, usvg};
    let limits = tree::Limits::default();
    // Loading the Mac's fonts takes a moment: only for a drawing with text in it (or packed, unknown).
    let has_text = bytes.starts_with(&[0x1F, 0x8B]) || bytes.windows(5).any(|w| w == b"<text" || w == b":text");
    let opts = usvg::Options {
        fontdb: if has_text { fonts() } else { Default::default() },
        image_href_resolver: tree::image_resolver(limits),
        ..usvg::Options::default()
    };
    let t = tree::parse(bytes, &limits, &opts).map_err(|e| format!("Could not read the drawing: {e}"))?;
    let (sw, sh) = (f64::from(t.size().width()), f64::from(t.size().height()));
    let long = sw.max(sh).max(1.0);
    let target = long.max(512.0).min(f64::from(max_side));
    let s = target / long;
    let (w, h) = (((sw * s).round() as u32).max(1), ((sh * s).round() as u32).max(1));
    let ts = draw::tiny_skia::Transform::from_scale(s as f32, s as f32);
    let pix = draw::render(&t, ts, w, h, 0, 1 << 30).map_err(|e| format!("Could not draw the picture: {}", e.message))?;
    // tiny-skia keeps colours multiplied by their opacity; the screen code wants them straight.
    let data = pix
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    image::RgbaImage::from_raw(w, h, data).ok_or_else(|| "bad buffer".to_string())
}

/// The Mac's fonts for text in drawings, loaded once.
fn fonts() -> std::sync::Arc<craft_svg::tree::usvg::fontdb::Database> {
    static DB: std::sync::OnceLock<std::sync::Arc<craft_svg::tree::usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    DB.get_or_init(|| {
        let mut db = craft_svg::tree::usvg::fontdb::Database::new();
        db.load_system_fonts();
        std::sync::Arc::new(db)
    })
    .clone()
}

/// Decode `bytes`, turn the picture upright and shrink it so its longest side is at most
/// `max_side` (never enlarged).
pub fn decode_rgba8(bytes: &[u8], max_side: u32) -> Result<image::RgbaImage, String> {
    let format = cc::detect(bytes).ok_or("Unknown picture format.")?;
    if let Some((w, h)) = probe_size(bytes)
        && u64::from(w) * u64::from(h) > MAX_PIXELS
    {
        return Err(format!("This picture is too large to show ({w} × {h})."));
    }
    let img = cc::decode(bytes).map_err(|e| format!("Could not read the picture: {e}"))?;
    let rgba = to_rgba8(&img, format)?;
    Ok(shrink(rgba, max_side))
}

/// 8-bit RGBA for the screen. Light values from EXR and Radiance HDR files are linear and may go
/// past 1.0: they get the sRGB curve and a soft roll-off of the highlights instead of being cut.
pub fn to_rgba8(img: &Image, format: Format) -> Result<image::RgbaImage, String> {
    let (w, h) = img.dimensions();
    let linear = img.sample_type() == SampleType::F32 && matches!(format, Format::OpenExr | Format::Hdr);
    let data = if linear {
        let f = img.to_rgba_f32(&cc::Limits::default()).map_err(crate::err)?;
        f.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let c = |v: f32| (srgb(tone(v)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                [c(p[0]), c(p[1]), c(p[2]), (p[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8]
            })
            .collect()
    } else {
        img.converted(ChannelLayout::Rgba, SampleType::U8).data().to_vec()
    };
    image::RgbaImage::from_raw(w, h, data).ok_or_else(|| "bad buffer".to_string())
}

/// A camera RAW file developed from its sensor data (see [`crate::raw`]).
pub fn decode_raw(bytes: &[u8], max_side: u32) -> Result<image::RgbaImage, String> {
    crate::raw::develop(bytes, max_side)
}

/// One picture of an animation.
pub struct Frame {
    pub image: image::RgbaImage,
    /// How long it stays on screen.
    pub delay_ms: u32,
}

/// Every frame of an animated GIF or WebP, each shrunk to `max_side`. An empty list for a still
/// picture or another format. The decoder caps the frame count and memory.
pub fn decode_frames(bytes: &[u8], max_side: u32) -> Result<Vec<Frame>, String> {
    let opts = cc::DecodeOptions::default();
    let frames = match cc::detect(bytes) {
        Some(Format::Gif) => cc::decode_gif_frames(bytes, &opts),
        Some(Format::WebP) if cc::webp_is_animated(bytes) => cc::decode_webp_frames(bytes, &opts),
        _ => return Ok(Vec::new()),
    }
    .map_err(|e| format!("Could not read the animation: {e}"))?;
    if frames.len() < 2 {
        return Ok(Vec::new());
    }
    frames
        .into_iter()
        .map(|f| {
            // Like web browsers: a frame time of 10 ms or less (often 0) means "unset", shown as 100 ms.
            let delay_ms = if f.delay_ms <= 10 { 100 } else { f.delay_ms };
            Ok(Frame { image: shrink(to_rgba8(&f.image, Format::Gif)?, max_side), delay_ms })
        })
        .collect()
}

/// Values up to 0.8 stay as they are; brighter ones bend smoothly towards 1.0.
fn tone(v: f32) -> f32 {
    let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
    const K: f32 = 0.8;
    if v <= K { v } else { K + (1.0 - K) * (1.0 - (-(v - K) / (1.0 - K)).exp()) }
}

fn srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

pub fn shrink(img: image::RgbaImage, max_side: u32) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max_side {
        return img;
    }
    let s = f64::from(max_side) / f64::from(w.max(h));
    let (nw, nh) = (((f64::from(w) * s).round() as u32).max(1), ((f64::from(h) * s).round() as u32).max(1));
    image::imageops::thumbnail(&img, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_keeps_mid_values_and_caps_highlights() {
        assert_eq!(tone(0.5), 0.5);
        assert!(tone(100.0) <= 1.0 && tone(100.0) > 0.99);
        assert!(tone(1.0) > tone(0.9));
        assert_eq!(tone(f32::NAN), 0.0);
    }

    /// Every extra format the codec library can write is read back the way the viewer reads it.
    #[test]
    fn extra_formats_decode_for_viewing() {
        let data: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 256) as u8, (i / 64 * 5) as u8, 90]).collect();
        let img = Image::from_raw(64, 48, ChannelLayout::Rgb, SampleType::U8, data).unwrap();
        for f in [Format::Tga, Format::Qoi, Format::Pnm, Format::Pcx, Format::Dds, Format::Jxl, Format::Tiff] {
            let Ok(bytes) = cc::encode(&img, f, &cc::EncodeOptions::default()) else {
                eprintln!("skip {f:?}: no encoder");
                continue;
            };
            let v = decode_rgba8(&bytes, 32).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!(v.dimensions(), (32, 24), "{f:?}");
        }
    }

    #[test]
    fn animated_gif_gives_every_frame_and_a_still_gives_none() {
        let mut gif = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
            for (i, c) in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]].into_iter().enumerate() {
                let img = image::RgbaImage::from_pixel(20, 10, image::Rgba(c));
                let ms = if i == 1 { 0 } else { 250 };
                let d = image::Delay::from_numer_denom_ms(ms, 1);
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, d)).unwrap();
            }
        }
        let f = decode_frames(&gif, 4096).unwrap();
        assert_eq!(f.len(), 3);
        assert_eq!(f[1].image.get_pixel(5, 5)[1], 255, "second frame is the green one");
        assert!(f[1].delay_ms > 10, "an unset frame time is not shown as zero");
        let mut still = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut still), image::ImageFormat::Png)
            .unwrap();
        assert!(decode_frames(&still, 4096).unwrap().is_empty());
    }

    #[test]
    fn svg_is_drawn_with_its_shape_and_transparency() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <rect x="100" width="100" height="100" fill="#ff0000"/></svg>"##;
        let img = decode_svg(svg, 4096).unwrap();
        let (w, h) = img.dimensions();
        assert_eq!(w, 2 * h, "keeps its shape");
        assert!(w >= 512, "small drawings are drawn big enough to look at");
        assert_eq!(img.get_pixel(w - 5, h / 2).0, [255, 0, 0, 255]);
        assert_eq!(img.get_pixel(5, h / 2)[3], 0, "the empty half stays transparent");
        assert!(decode_svg(svg, 100).unwrap().width() <= 100);
    }

    #[test]
    fn linear_light_gets_the_srgb_curve() {
        let px: Vec<u8> = [0.18f32, 0.18, 0.18, 1.0].iter().flat_map(|v| v.to_ne_bytes()).collect();
        let img = Image::from_raw(1, 1, ChannelLayout::Rgba, SampleType::F32, px).unwrap();
        let v = to_rgba8(&img, Format::OpenExr).unwrap();
        // Middle grey (18 % linear) shows as about 118 of 255, not 46.
        assert!((115..=120).contains(&v.get_pixel(0, 0)[0]), "{:?}", v.get_pixel(0, 0));
    }
}
