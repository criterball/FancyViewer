//! Develop RAW files from their sensor data and save each as `<name>.png` in a folder:
//! `cargo run --release -p fv-image --example develop -- <out dir> <max side> <files>`.
//! With `FV_COMPARE=1` it also writes `<name>.cmp.png`: ours on the left, the camera's own preview on the right.
fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("out dir"));
    let side: u32 = args.next().and_then(|s| s.parse().ok()).expect("max side");
    std::fs::create_dir_all(&out).unwrap();
    for f in args {
        let p = std::path::Path::new(&f);
        let bytes = std::fs::read(p).unwrap();
        let t = std::time::Instant::now();
        match fv_image::raw::develop(&bytes, side) {
            Ok(img) => {
                let name = out.join(format!("{}.png", p.file_name().unwrap().to_string_lossy()));
                println!("{f}: {}x{} in {:?}", img.width(), img.height(), t.elapsed());
                img.save(name).unwrap();
                if std::env::var_os("FV_COMPARE").is_some()
                    && let Some(j) = craft_raw::embedded_jpeg_preview(&bytes)
                    && let Ok(pv) = image::load_from_memory(&j)
                {
                    // The preview is stored as the sensor sees it: turn it like the picture.
                    let pv = match craft_raw::orientation(&bytes).unwrap_or(1) {
                        6 => pv.rotate90(),
                        8 => pv.rotate270(),
                        3 => pv.rotate180(),
                        _ => pv,
                    };
                    let pv = pv.resize(img.width(), img.height(), image::imageops::FilterType::Triangle).to_rgba8();
                    let mut sheet = image::RgbaImage::new(img.width() + pv.width() + 8, img.height().max(pv.height()));
                    image::imageops::overlay(&mut sheet, &img, 0, 0);
                    image::imageops::overlay(&mut sheet, &pv, i64::from(img.width() + 8), 0);
                    sheet.save(out.join(format!("{}.cmp.png", p.file_name().unwrap().to_string_lossy()))).unwrap();
                }
            }
            Err(e) => println!("{f}: {e}"),
        }
    }
}
