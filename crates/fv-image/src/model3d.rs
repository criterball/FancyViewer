//! 3D models (3D-printing and exchange files: STL, 3MF, OBJ, PLY, glTF / GLB), shown as pictures.
//!
//! The files are read by craft-mesh (craft-libs). Drawing is our own small renderer: every triangle is
//! projected (orthographic: the sizes on screen match the model, as in a printer's preview), hidden
//! parts are removed with a depth buffer, and each face is lit by a light from the viewer's upper left.
//! Both sides of a face are lit, so models with flipped faces still look whole.
//!
//! Big models are refused, not drawn slowly: at most [`MAX_TRIANGLES`] triangles (after copies of
//! parts are placed) and [`MAX_FILE`] bytes, so a 3D scan with many millions of triangles can never
//! freeze the computer.

use craft_mesh as cm;

/// Most triangles shown (a typical print is 50 000 to 1 million; scans go far beyond).
pub const MAX_TRIANGLES: usize = 2_000_000;
/// Largest file read (a binary STL of 2 million triangles is 100 MB; text formats are bigger).
pub const MAX_FILE: u64 = 300 << 20;

/// File name endings of the 3D formats.
pub const EXTENSIONS: [&str; 6] = ["stl", "3mf", "obj", "ply", "gltf", "glb"];

/// A model ready to draw: triangles in world space (Y up), one colour each.
pub struct Model {
    pub tris: Vec<[[f32; 3]; 3]>,
    pub colors: Vec<[u8; 3]>,
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Separate objects (placed meshes) in the file.
    pub objects: usize,
    pub warnings: Vec<String>,
}

impl Model {
    pub fn triangles(&self) -> usize {
        self.tris.len()
    }

    /// Size of the model along X, Y (up) and Z, in the file's units (millimetres for STL and 3MF).
    pub fn size(&self) -> [f32; 3] {
        [0, 1, 2].map(|i| (self.max[i] - self.min[i]).max(0.0))
    }
}

/// How the model is seen: turned `yaw` degrees around the up axis, tilted `pitch` degrees, `zoom` × fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for View {
    /// A three-quarter view from slightly above, like a printer's preview.
    fn default() -> Self {
        View { yaw: -35.0, pitch: 25.0, zoom: 1.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Stl,
    ThreeMf,
    Obj,
    Ply,
    Gltf,
}

/// The format from the content (never only the name).
fn kind(b: &[u8]) -> Option<Kind> {
    if b.starts_with(b"glTF") {
        return Some(Kind::Gltf);
    }
    if b.starts_with(b"PK\x03\x04") {
        return Some(Kind::ThreeMf);
    }
    if b.starts_with(b"ply") {
        return Some(Kind::Ply);
    }
    let head = &b[..b.len().min(4096)];
    let text = String::from_utf8_lossy(head);
    let t = text.trim_start();
    if t.starts_with('{') && text.contains("\"asset\"") {
        return Some(Kind::Gltf);
    }
    if t.starts_with("solid") && text.contains("facet") {
        return Some(Kind::Stl);
    }
    // Binary STL: an 80-byte header, a triangle count, then 50 bytes per triangle.
    if b.len() >= 84 {
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as u64;
        if 84 + 50 * n == b.len() as u64 {
            return Some(Kind::Stl);
        }
    }
    if text.lines().any(|l| l.starts_with("v ") || l.starts_with("f ")) {
        return Some(Kind::Obj);
    }
    None
}

/// Whether these bytes look like a 3D model file.
pub fn is_model(bytes: &[u8]) -> bool {
    kind(bytes).is_some()
}

fn too_big(n: usize) -> String {
    format!(
        "This model has too many triangles to show (over {} million; FancyViewer shows models up to {} million).",
        n / 1_000_000,
        MAX_TRIANGLES / 1_000_000
    )
}

/// Read a model file within the limits.
pub fn load(bytes: &[u8]) -> Result<Model, String> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(format!(
            "This 3D file is too large to show ({} MB; FancyViewer shows files up to {} MB).",
            bytes.len() >> 20,
            MAX_FILE >> 20
        ));
    }
    let k = kind(bytes).ok_or("This is not a 3D model FancyViewer can read.")?;
    let limits = cm::Limits {
        max_triangles: MAX_TRIANGLES,
        max_vertices: MAX_TRIANGLES * 3,
        max_data_bytes: (MAX_FILE as usize) * 2,
        ..cm::Limits::default()
    };
    let mut none = cm::no_external;
    let scene = match k {
        Kind::Stl => cm::stl::read(bytes, &limits),
        Kind::ThreeMf => cm::threemf::read(bytes, &limits),
        Kind::Obj => cm::obj::read(bytes, &limits, &mut none),
        Kind::Ply => cm::ply::read(bytes, &limits),
        Kind::Gltf => cm::gltf::read(bytes, &limits, &mut none),
    };
    let scene = scene.map_err(|e| {
        let s = e.to_string();
        if s.contains("triangle") || s.contains("vertices") || s.contains("limit") {
            too_big(MAX_TRIANGLES)
        } else {
            format!("Could not read the 3D model: {s}")
        }
    })?;
    // 3D-printing and scan formats are Z up; glTF and OBJ are Y up.
    let z_up = matches!(k, Kind::Stl | Kind::ThreeMf | Kind::Ply);
    build(&scene, &limits, z_up)
}

fn srgb8(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + 0.5) as u8
}

/// The usual colour of an unpainted model: a light grey with a touch of blue.
const PLAIN: [u8; 3] = [190, 196, 206];

fn build(scene: &cm::Scene, limits: &cm::Limits, z_up: bool) -> Result<Model, String> {
    let placed = scene.instances(limits).map_err(|e| format!("Could not read the 3D model: {e}"))?;
    let total: usize = placed.iter().filter_map(|(m, _)| scene.meshes.get(*m)).map(|m| {
        m.parts.iter().map(cm::Part::triangle_count).sum::<usize>()
    }).sum();
    if total > MAX_TRIANGLES {
        return Err(too_big(total));
    }
    if total == 0 {
        return Err("This 3D file has no surfaces to show.".into());
    }
    let mut tris = Vec::with_capacity(total);
    let mut colors = Vec::with_capacity(total);
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let up = |p: [f64; 3]| -> [f32; 3] {
        if z_up { [p[0] as f32, p[2] as f32, -p[1] as f32] } else { [p[0] as f32, p[1] as f32, p[2] as f32] }
    };
    for (mi, m) in &placed {
        let Some(mesh) = scene.meshes.get(*mi) else { continue };
        for part in &mesh.parts {
            let base = part
                .material
                .and_then(|i| scene.materials.get(i))
                .map(|mat| [0, 1, 2].map(|i| srgb8(mat.base_color[i])));
            for [a, b, c] in part.triangles_in(&mesh.positions) {
                let pts = [a, b, c].map(|k| mesh.positions.get(k.position as usize).copied());
                let [Some(pa), Some(pb), Some(pc)] = pts else { continue };
                let tri = [pa, pb, pc].map(|p| up(cm::transform_point(m, p)));
                if tri.iter().flatten().any(|v| !v.is_finite()) {
                    continue;
                }
                for v in &tri {
                    for i in 0..3 {
                        min[i] = min[i].min(v[i]);
                        max[i] = max[i].max(v[i]);
                    }
                }
                let col = if mesh.colors.len() == mesh.positions.len() {
                    let avg = |i: usize| {
                        [a, b, c].iter().map(|k| mesh.colors[k.position as usize][i]).sum::<f32>() / 3.0
                    };
                    [srgb8(avg(0)), srgb8(avg(1)), srgb8(avg(2))]
                } else {
                    base.unwrap_or(PLAIN)
                };
                tris.push(tri);
                colors.push(col);
            }
        }
    }
    if tris.is_empty() {
        return Err("This 3D file has no surfaces to show.".into());
    }
    Ok(Model { tris, colors, min, max, objects: placed.len(), warnings: scene.warnings.clone() })
}

/// Draw the model at `w` × `h` pixels. The background is transparent.
pub fn render(model: &Model, view: View, w: u32, h: u32) -> image::RgbaImage {
    let (w, h) = (w.max(1), h.max(1));
    let mut img = image::RgbaImage::new(w, h);
    let mut depth = vec![f32::NEG_INFINITY; (w * h) as usize];
    let center = [0, 1, 2].map(|i| (model.min[i] + model.max[i]) / 2.0);
    let radius = {
        let s = model.size();
        (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt().max(1e-6) / 2.0
    };
    let scale = (w.min(h) as f32 / 2.0) * 0.92 / radius * view.zoom.max(0.05);
    let (sy, cy) = view.yaw.to_radians().sin_cos();
    let (sp, cp) = view.pitch.to_radians().sin_cos();
    // World (Y up) to view: turn around Y by yaw, then tilt around X by pitch; +Z faces the viewer.
    let to_view = |p: [f32; 3]| -> [f32; 3] {
        let (x, y, z) = (p[0] - center[0], p[1] - center[1], p[2] - center[2]);
        let (x1, z1) = (x * cy + z * sy, -x * sy + z * cy);
        let (y2, z2) = (y * cp - z1 * sp, y * sp + z1 * cp);
        [x1 * scale + w as f32 / 2.0, h as f32 / 2.0 - y2 * scale, z2]
    };
    let light = {
        let l = [-0.45f32, 0.55, 1.0];
        let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        l.map(|v| v / n)
    };
    for (t, col) in model.tris.iter().zip(&model.colors) {
        let [a, b, c] = t.map(to_view);
        // Face normal in view space (screen Y points down, so flip it back).
        let u = [b[0] - a[0], -(b[1] - a[1]), b[2] - a[2]];
        let v = [c[0] - a[0], -(c[1] - a[1]), c[2] - a[2]];
        let mut n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len <= 0.0 {
            continue;
        }
        n = n.map(|x| x / len);
        if n[2] < 0.0 {
            n = n.map(|x| -x); // both sides lit
        }
        let lit = 0.28 + 0.72 * (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
        let shade = |i: usize| (f32::from(col[i]) * lit).min(255.0) as u8;
        let px = image::Rgba([shade(0), shade(1), shade(2), 255]);
        fill(&mut img, &mut depth, w, h, [a, b, c], px);
    }
    img
}

/// Fill one projected triangle, keeping the nearest surface at every pixel.
fn fill(img: &mut image::RgbaImage, depth: &mut [f32], w: u32, h: u32, p: [[f32; 3]; 3], px: image::Rgba<u8>) {
    let edge = |a: [f32; 3], b: [f32; 3], x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let area = edge(p[0], p[1], p[2][0], p[2][1]);
    if area.abs() < 1e-9 {
        return;
    }
    let x0 = p.iter().map(|q| q[0]).fold(f32::INFINITY, f32::min).floor().max(0.0) as u32;
    let x1 = p.iter().map(|q| q[0]).fold(f32::NEG_INFINITY, f32::max).ceil().min(w as f32 - 1.0);
    let y0 = p.iter().map(|q| q[1]).fold(f32::INFINITY, f32::min).floor().max(0.0) as u32;
    let y1 = p.iter().map(|q| q[1]).fold(f32::NEG_INFINITY, f32::max).ceil().min(h as f32 - 1.0);
    if x1 < 0.0 || y1 < 0.0 {
        return;
    }
    let (x1, y1) = (x1 as u32, y1 as u32);
    for y in y0..=y1 {
        let fy = y as f32 + 0.5;
        for x in x0..=x1 {
            let fx = x as f32 + 0.5;
            let w0 = edge(p[1], p[2], fx, fy) / area;
            let w1 = edge(p[2], p[0], fx, fy) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
            let i = (y * w + x) as usize;
            if z > depth[i] {
                depth[i] = z;
                img.put_pixel(x, y, px);
            }
        }
    }
}

/// The browser's tile colour: thumbnails are kept as JPEG (no transparency), so the model is put on it.
const TILE: [u8; 3] = [0x33, 0x36, 0x3b];

/// A finished picture of the model for thumbnails and previews: drawn at twice the size and shrunk
/// (smooth edges), longest side `max_side`, in the default view, on the browser's tile colour.
pub fn picture(bytes: &[u8], max_side: u32) -> Result<image::RgbaImage, String> {
    let m = load(bytes)?;
    let side = max_side.clamp(16, 2048);
    let big = render(&m, View::default(), side * 2, side * 2);
    let mut small = image::imageops::thumbnail(&big, side, side);
    for p in small.pixels_mut() {
        let a = u16::from(p[3]);
        for i in 0..3 {
            p[i] = ((u16::from(p[i]) * a + u16::from(TILE[i]) * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    Ok(small)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube as binary STL, 12 triangles.
    fn cube_stl() -> Vec<u8> {
        let v = |i: u8| [(i & 1) as f32 * 20.0, ((i >> 1) & 1) as f32 * 10.0, ((i >> 2) & 1) as f32 * 5.0];
        let faces = [[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1], [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3]];
        let mut b = vec![0u8; 80];
        b.extend((faces.len() as u32).to_le_bytes());
        for f in faces {
            b.extend([0f32; 3].iter().flat_map(|x| x.to_le_bytes()));
            for i in f {
                b.extend(v(i).iter().flat_map(|x| x.to_le_bytes()));
            }
            b.extend([0u8, 0]);
        }
        b
    }

    #[test]
    fn a_cube_is_read_measured_and_drawn() {
        let m = load(&cube_stl()).unwrap();
        assert_eq!(m.triangles(), 12);
        // 20 × 10 × 5 mm, Z up in the file: 5 mm is the height (Y) here.
        let s = m.size();
        assert!((s[0] - 20.0).abs() < 1e-4 && (s[1] - 5.0).abs() < 1e-4 && (s[2] - 10.0).abs() < 1e-4, "{s:?}");
        let img = render(&m, View::default(), 200, 200);
        let drawn = img.pixels().filter(|p| p[3] == 255).count();
        assert!(drawn > 2000, "the cube covers part of the picture ({drawn})");
        assert_eq!(img.get_pixel(0, 0)[3], 0, "the corner stays transparent");
        // Lit faces differ in brightness: the cube does not come out as one flat shape.
        let shades: std::collections::HashSet<u8> = img.pixels().filter(|p| p[3] == 255).map(|p| p[0]).collect();
        assert!(shades.len() >= 2);
    }

    #[test]
    fn too_many_triangles_are_refused_before_drawing() {
        // A binary STL that says it has more triangles than allowed (and has them).
        let n = MAX_TRIANGLES + 1;
        let mut b = vec![0u8; 80];
        b.extend((n as u32).to_le_bytes());
        b.resize(84 + 50 * n, 0);
        let e = load(&b).err().unwrap_or_default();
        assert!(e.contains("too many triangles"), "{e}");
    }

    #[test]
    fn not_a_model_is_a_plain_error() {
        assert!(load(b"hello").is_err());
        assert!(!is_model(b"\x89PNG\r\n\x1a\n"));
    }
}
