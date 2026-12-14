//! Print what FancyViewer's own reader finds in files: `cargo run -p fv-meta --example info -- <file>…`
fn main() {
    for p in std::env::args_os().skip(1) {
        let t = std::time::Instant::now();
        match fv_meta::info::read_info(std::path::Path::new(&p)) {
            Ok(i) => {
                let took = t.elapsed();
                println!(
                    "== {} ({} tags, {:.1} ms)",
                    std::path::Path::new(&p).display(),
                    i.tags.len(),
                    took.as_secs_f64() * 1000.0
                );
                for tag in &i.tags {
                    println!("{:<14} {:<28} {}", tag.group, tag.name, tag.value);
                }
            }
            Err(e) => println!("== {}: {e}", std::path::Path::new(&p).display()),
        }
    }
}
