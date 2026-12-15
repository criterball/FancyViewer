//! Opens each file the way the viewer does and reports what came out:
//! `cargo run -p fv-thumb --example try -- [--save <folder>] <files…>`.

use std::io::Read;
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let save = if args.first().is_some_and(|a| a == "--save") {
        args.remove(0);
        Some(std::path::PathBuf::from(args.remove(0)))
    } else {
        None
    };
    let mut sheet: Vec<image::RgbImage> = vec![];
    for a in &args {
        let p = Path::new(&a);
        let mut head = vec![];
        let _ = std::fs::File::open(p).and_then(|f| f.take(512).read_to_end(&mut head));
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let fmt = fv_scan::sniff(&head, &ext);
        let t = std::time::Instant::now();
        match fv_thumb::load(p, fmt, 1280) {
            Ok(img) => {
                println!("{:<28} {:<8} {}x{} in {:?}", a, fmt.name(), img.width(), img.height(), t.elapsed());
                sheet.push(image::imageops::thumbnail(&img.to_rgb8(), 200, 200));
                if let Some(d) = &save {
                    let name = p.file_name().unwrap().to_string_lossy().replace('.', "_") + ".png";
                    img.to_rgb8().save(d.join(name)).unwrap();
                }
            }
            Err(e) => println!("{:<28} {:<8} FAILED: {e}", a, fmt.name()),
        }
    }
    // All results side by side (5 per row, in the order given) for a quick look.
    if let Some(d) = &save {
        let rows = sheet.len().div_ceil(5) as u32;
        let mut out = image::RgbImage::from_pixel(5 * 210, rows.max(1) * 210, image::Rgb([40, 40, 40]));
        for (i, t) in sheet.iter().enumerate() {
            let (x, y) = ((i % 5) as i64 * 210 + 5, (i / 5) as i64 * 210 + 5);
            image::imageops::overlay(&mut out, t, x, y);
        }
        out.save(d.join("_sheet.png")).unwrap();
    }
}
