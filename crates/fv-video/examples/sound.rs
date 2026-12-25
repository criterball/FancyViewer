//! Decode a video's sound like the player does and print how much there is:
//! `cargo run --release -p fv-video --example sound -- <files…>` (`FANCYVIEWER_NO_AVF=1` for our own decoders).
fn main() {
    for a in std::env::args().skip(1) {
        let p = std::path::Path::new(&a);
        let Some(mut s) = fv_video::play::sound(p, std::env::var("FV_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0)) else {
            println!("{a}: no sound we can play");
            continue;
        };
        let t = std::time::Instant::now();
        let (mut first, mut end, mut rate, mut peak, mut sum, mut n) = (None, 0.0, 0, 0f32, 0f64, 0usize);
        while t.elapsed().as_secs() < 60 {
            match s.try_next() {
                Some(b) => {
                    first.get_or_insert(b.time);
                    rate = b.rate;
                    end = b.time + (b.stereo.len() / 2) as f64 / f64::from(b.rate.max(1));
                    for v in &b.stereo {
                        peak = peak.max(v.abs());
                        sum += f64::from(v * v);
                    }
                    n += b.stereo.len();
                }
                None if s.ended() => break,
                None => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
        let rms = (sum / n.max(1) as f64).sqrt();
        println!("{a}: {rate} Hz, {:.2}..{end:.2} s, peak {peak:.3}, rms {rms:.4}", first.unwrap_or(-1.0));
    }
}
