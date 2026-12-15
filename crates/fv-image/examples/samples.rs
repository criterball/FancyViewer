//! Writes one test picture in every format the codec library can write, for trying the viewer:
//! `cargo run -p fv-image --example samples -- <folder>`.

use craft_image_codecs as cc;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (600u32, 400u32);
    let data: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            let ring = ((x as i32 - 300).pow(2) + (y as i32 - 200).pow(2)) < 120 * 120;
            if ring { [250, 200, 40] } else { [(x * 255 / w) as u8, (y * 255 / h) as u8, 160] }
        })
        .collect();
    let img = cc::Image::from_raw(w, h, cc::ChannelLayout::Rgb, cc::SampleType::U8, data).unwrap();
    // An animated GIF: a yellow ball moving across in 8 frames, 0.25 s each.
    let mut gif = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut gif);
        enc.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for f in 0..8i32 {
            let img = image::RgbaImage::from_fn(400, 200, |x, y| {
                let (dx, dy) = (x as i32 - (40 + f * 45), y as i32 - 100);
                if dx * dx + dy * dy < 900 { image::Rgba([250, 200, 40, 255]) } else { image::Rgba([30, 60, 120, 255]) }
            });
            let d = image::Delay::from_numer_denom_ms(250, 1);
            enc.encode_frame(image::Frame::from_parts(img, 0, 0, d)).unwrap();
        }
    }
    std::fs::write(dir.join("moving.gif"), gif).unwrap();
    use cc::Format::*;
    let list = [
        (Tga, "tga"), (Ico, "ico"), (Qoi, "qoi"), (Pnm, "ppm"), (Pcx, "pcx"), (Xpm, "xpm"), (Dds, "dds"),
        (OpenExr, "exr"), (Hdr, "hdr"), (Fits, "fits"), (Dpx, "dpx"), (Cineon, "cin"), (Iff, "iff"),
        (SunRaster, "ras"), (Sgi, "sgi"), (JpegLs, "jls"), (Jxl, "jxl"), (Tiff, "tif"), (Avif, "avif"),
    ];
    for (f, ext) in list {
        let small = match f {
            Ico => img.clone().resized_for_test(),
            // Film and HDR formats hold linear light, not screen values.
            OpenExr | Hdr => linear(&img),
            _ => img.clone(),
        };
        match cc::encode(&small, f, &cc::EncodeOptions::default()) {
            Ok(b) => {
                std::fs::write(dir.join(format!("sample.{ext}")), b).unwrap();
                println!("wrote {ext}");
            }
            Err(e) => println!("no {ext}: {e}"),
        }
    }
}

fn linear(img: &cc::Image) -> cc::Image {
    let lin = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let data: Vec<u8> = img.data().iter().flat_map(|&v| lin(v).to_ne_bytes()).collect();
    let (w, h) = img.dimensions();
    cc::Image::from_raw(w, h, cc::ChannelLayout::Rgb, cc::SampleType::F32, data).unwrap()
}

trait Small {
    fn resized_for_test(self) -> cc::Image;
}
impl Small for cc::Image {
    /// ICO holds at most 256 × 256.
    fn resized_for_test(self) -> cc::Image {
        let rgb = image::RgbImage::from_raw(600, 400, self.data().to_vec()).unwrap();
        let s = image::imageops::thumbnail(&rgb, 240, 160);
        cc::Image::from_raw(240, 160, cc::ChannelLayout::Rgb, cc::SampleType::U8, s.into_raw()).unwrap()
    }
}
