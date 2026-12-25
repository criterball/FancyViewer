//! Play a video like the viewer does and save a few of its pictures as PNG:
//! `cargo run --release -p fv-video --example stills -- <out dir> <files…>` (frames 0, 5, 30, 100 and the last).
fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("out dir"));
    std::fs::create_dir_all(&out).unwrap();
    for a in args {
        let p = std::path::Path::new(&a);
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let mut s = fv_video::play::pictures(p, std::env::var("FV_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0), 640);
        let t = std::time::Instant::now();
        let mut n = 0usize;
        let mut last = None;
        while t.elapsed().as_secs() < 60 {
            match s.try_next() {
                Some(f) => {
                    if std::env::var_os("FV_TIMES").is_some() { eprintln!("{n}: {:.3}", f.time); }
                    if [0, 5, 30, 100, 150, 200, 225].contains(&n) {
                        save(&out, &name, n, &f);
                    }
                    n += 1;
                    last = Some(f);
                }
                None if s.ended() => break,
                None => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        }
        if let Some(f) = &last {
            save(&out, &name, 99999, f);
        }
        println!("{a}: {n} pictures in {:.1} s, last at {:.2} s", t.elapsed().as_secs_f64(), last.map_or(-1.0, |f| f.time));
    }
}

fn save(out: &std::path::Path, name: &str, n: usize, f: &fv_video::play::Frame) {
    let img = image::RgbaImage::from_raw(f.width, f.height, f.rgba.clone()).unwrap();
    img.save(out.join(format!("{name}.{n:05}.png"))).unwrap();
}
