//! Print the current desktop wallpaper and its style (reads only):
//! `cargo run -p fv-platform --example wallpaper`.
fn main() {
    match fv_platform::current_wallpaper() {
        Ok((p, s)) => println!("{} ({})", p.display(), s.name()),
        Err(e) => println!("error: {e}"),
    }
}
