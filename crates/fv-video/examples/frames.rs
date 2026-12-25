//! Read every frame of an animated picture (animated AVIF): `cargo run -p fv-video --example frames -- <file>`.
fn main() {
    for f in std::env::args().skip(1) {
        let bytes = std::fs::read(&f).unwrap();
        match fv_video::frames_bytes(&bytes, 512) {
            Ok(v) => {
                let total: u32 = v.iter().map(|x| x.1).sum();
                for (img, ms) in &v {
                    println!("  {ms} ms, centre pixel {:?}", img.get_pixel(img.width() / 2, img.height() / 2).0);
                }
                println!("{f}: {} frames, {} ms in all", v.len(), total);
                if let Some((img, _)) = v.get(v.len() / 2) {
                    println!("  middle frame {}x{}", img.width(), img.height());
                }
            }
            Err(e) => println!("{f}: {e}"),
        }
    }
}
