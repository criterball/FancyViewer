//! `cargo run -p fv-platform --example volumes`: the drives FancyViewer sees, with their kind.

fn main() {
    for v in fv_platform::volumes() {
        println!("{:?}\t{}\t{}", v.kind, v.path.display(), v.label);
    }
}
