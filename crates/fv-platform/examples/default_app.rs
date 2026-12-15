//! `cargo run -p fv-platform --example default_app -- <uti> [bundle-id]`: shows (or sets) which app opens
//! a kind of file.

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let uti = a.first().expect("uti");
    if let Some(b) = a.get(1) {
        println!("set: {:?}", fv_platform::default_app::set(uti, b));
    }
    println!("{uti}: {:?}", fv_platform::default_app::get(uti));
}
