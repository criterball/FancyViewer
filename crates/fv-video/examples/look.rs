//! Opens each video like the app does and reports what it found:
//! `cargo run -p fv-video --example look -- <files…>` (writes `<file>.poster.png` beside nothing: to the temp folder).

fn main() {
    for a in std::env::args().skip(1) {
        let p = std::path::Path::new(&a);
        let info = fv_video::play::info(p);
        let poster = fv_video::poster(p, 640);
        let mut s = fv_video::play::pictures(p, 0.0, 640);
        let (mut n, mut last) = (0, -1.0);
        let t = std::time::Instant::now();
        while t.elapsed().as_secs() < 20 {
            match s.try_next() {
                Some(f) => {
                    n += 1;
                    last = f.time;
                }
                None if s.ended() => break,
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        println!(
            "{a}: info {:?} | poster {:?} | {n} frames, last at {last:.2} s",
            info.map(|i| (i.width, i.height, (i.duration * 100.0).round() / 100.0, i.has_audio)),
            poster.as_ref().map(|i| i.dimensions()),
        );
        if let Ok(img) = poster {
            let out = std::env::temp_dir().join(format!("{}.png", p.file_name().unwrap().to_string_lossy()));
            img.save(&out).unwrap();
        }
    }
}
