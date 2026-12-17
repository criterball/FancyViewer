//! `cargo run -p fv-image --example jpegq -- <files.jpg…>`: estimated quality, colour detail and type.

fn main() {
    for a in std::env::args().skip(1) {
        let b = std::fs::read(&a).unwrap_or_default();
        println!("{a}: {:?}", fv_image::jpegq::inspect(&b));
    }
}
