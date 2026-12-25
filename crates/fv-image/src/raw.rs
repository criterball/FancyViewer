//! Camera RAW files developed from their sensor data, for showing on screen.
//!
//! craft-raw reads the file (container, decompression, levels, colour filter layout, colour tags); the
//! develop stage here is our own and kept simple, for viewing:
//! black and white levels → white balance → demosaic → camera colours to sRGB → exposure → tone → sRGB curve.
//!
//! Demosaic: a 2 × 2 Bayer layout is filled in with gradient-corrected linear interpolation (each missing
//! colour from its neighbours, corrected by how the known colour changes there); any other layout (X-Trans)
//! takes the mean of each colour in a small window. When the picture is shown at half size or less, cells of
//! the colour pattern are merged instead: quicker and just as sharp at that size.
//!
//! Colours: a DNG (or another file with colour matrices) is turned to sRGB with its own matrix; other makes
//! keep the camera's white balance and get a general camera-to-sRGB matrix, close but not exact (no
//! per-camera colour data yet).
#![allow(clippy::chunks_exact_to_as_chunks)] // the plain form reads more clearly here

use rayon::prelude::*;

/// Most pixels of a sensor picture we develop.
const MAX_SENSOR_PIXELS: usize = 400_000_000;

/// Whether the bytes are a camera RAW file whose sensor data we can read.
pub fn is_raw(bytes: &[u8]) -> bool {
    craft_raw::probe(bytes).is_some_and(|f| f.is_supported())
}

/// Develop a RAW file to an upright 8-bit RGBA picture, longest side at most `max_side`.
pub fn develop(bytes: &[u8], max_side: u32) -> Result<image::RgbaImage, String> {
    let mut limits = craft_raw::Limits::default();
    limits.max_samples = MAX_SENSOR_PIXELS * 3;
    let mut raw = craft_raw::decode_with(bytes, &limits).map_err(|e| format!("Could not read the RAW file: {e}"))?;
    raw.apply_linearization();
    let lin = linear_rgb(&raw, max_side)?;
    let no_colour_data = raw.color.color_matrix.iter().all(Option::is_none);
    // Files without colour data: learn the camera's colours and brightness from its own preview picture
    // in the file; failing that, a general matrix and half a stop (about what cameras add).
    let fitted = if no_colour_data { fit_to_preview(bytes, &lin) } else { None };
    if std::env::var_os("FV_RAW_DEBUG").is_some() {
        eprintln!("colour data: {}, fitted from the preview: {fitted:?}", !no_colour_data);
    }
    let (m, gain) = match fitted {
        Some(f) => f,
        None => {
            // The file's own exposure advice (DNG).
            let ev = raw.color.baseline_exposure.clamp(-2.0, 3.0) as f32 + if no_colour_data { 0.5 } else { 0.0 };
            (to_srgb_matrix(&raw), 2f32.powf(ev))
        }
    };
    let (w, h) = (lin.width, lin.height);
    let mut out = vec![255u8; w * h * 4];
    out.par_chunks_mut(w * 4).zip(lin.rgb.par_chunks(w * 3)).for_each(|(o, i)| {
        for (o, p) in o.as_chunks_mut::<4>().0.iter_mut().zip(i.chunks_exact(3)) {
            for c in 0..3 {
                let v = (m[c][0] * p[0] + m[c][1] * p[1] + m[c][2] * p[2]) * gain;
                o[c] = (finish(v) * 255.0 + 0.5) as u8;
            }
        }
    });
    let mut img = image::RgbaImage::from_raw(w as u32, h as u32, out).ok_or("bad buffer")?;
    // Rows of a sensor whose pixels are not square (a few old bodies) are stretched to the right shape.
    let aspect = if raw.pixel_aspect.is_finite() && raw.pixel_aspect > 0.0 { raw.pixel_aspect } else { 1.0 };
    if (aspect - 1.0).abs() > 0.01 {
        let nh = ((h as f32 * aspect * lin.scale_y).round() as u32).max(1);
        img = image::imageops::resize(&img, w as u32, nh, image::imageops::FilterType::Triangle);
    }
    let img = orient(img, raw.orientation.to_exif());
    Ok(crate::view::shrink(img, max_side))
}

/// White-balanced linear RGB in the camera's colours, 0..1 (1 = clipped).
struct Linear {
    width: usize,
    height: usize,
    rgb: Vec<f32>,
    /// Rows kept for each sensor row (1, or 1/2 when cells were merged).
    scale_y: f32,
}

/// The picture area: the default crop inside the active area.
fn picture_area(raw: &craft_raw::RawImage) -> craft_raw::Rect {
    let aa = raw.active_area.clipped(raw.width, raw.height);
    let aa = if aa.width == 0 || aa.height == 0 { craft_raw::Rect::new(0, 0, raw.width, raw.height) } else { aa };
    let c = raw.crop;
    if c.width == 0 || c.height == 0 {
        return aa;
    }
    let r = craft_raw::Rect::new(aa.x + c.x, aa.y + c.y, c.width, c.height).clipped(aa.x + aa.width, aa.y + aa.height);
    if r.width < 16 || r.height < 16 { aa } else { r }
}

/// Camera white balance as multipliers for red, green and blue (green = 1).
fn white_balance(raw: &craft_raw::RawImage) -> [f32; 3] {
    let ok = |m: [f32; 3]| m.iter().all(|v| v.is_finite() && *v > 0.05 && *v < 20.0);
    if let Some(n) = raw.color.as_shot_neutral {
        let m = [(n[1] / n[0]) as f32, 1.0, (n[1] / n[2]) as f32];
        if ok(m) {
            return m;
        }
    }
    if let Some(m) = raw.wb_multipliers {
        let m = [m[0] / m[1], 1.0, m[2] / m[1]];
        if ok(m) {
            return m;
        }
    }
    [1.0; 3]
}

fn linear_rgb(raw: &craft_raw::RawImage, max_side: u32) -> Result<Linear, String> {
    let area = picture_area(raw);
    let (aw, ah) = (area.width, area.height);
    if aw * ah > MAX_SENSOR_PIXELS {
        return Err(format!("This RAW picture is too large to show ({aw} × {ah})."));
    }
    let aa = raw.active_area.clipped(raw.width, raw.height);
    let cpp = raw.cpp;
    if raw.data.len() < raw.width * raw.height * cpp {
        return Err("The RAW file holds fewer samples than its size says.".into());
    }
    let wb = white_balance(raw);
    // A sample at full-data position (x, y), black taken away and scaled so white = 1.
    let level = |x: usize, y: usize, s: usize| -> f32 {
        let black = raw.black.at(x.saturating_sub(aa.x), y.saturating_sub(aa.y), s, cpp);
        let white = raw.white_at(s);
        let range = (white - black).max(1e-6);
        let v = raw.data.get((y * raw.width + x) * cpp + s);
        ((v - black) / range).clamp(0.0, 1.0)
    };
    match (&raw.cfa, cpp) {
        (Some(cfa), 1) => {
            // The pattern as seen from the picture area's corner.
            let cfa = cfa.shifted(area.x % cfa.width, area.y % cfa.height);
            let half = (aw.max(ah) / 2) as u32 >= max_side;
            // The sensor samples of the area, levelled; clipped samples stay at 1.
            let mut s = vec![0f32; aw * ah];
            s.par_chunks_mut(aw).enumerate().for_each(|(y, row)| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = level(area.x + x, area.y + y, 0) * wb[cfa.color_at(x, y).min(2) as usize];
                }
            });
            let (w, h, mut rgb, scale_y) = if half {
                let (w, h, rgb) = merge_cells(&s, aw, ah, &cfa);
                (w, h, rgb, h as f32 / ah as f32)
            } else if cfa.is_bayer() {
                (aw, ah, bayer(&s, aw, ah, &cfa), 1.0)
            } else {
                (aw, ah, window_mean(&s, aw, ah, &cfa), 1.0)
            };
            clip_highlights(&mut rgb, wb);
            Ok(Linear { width: w, height: h, rgb, scale_y })
        }
        (_, 1) => {
            // Black and white sensor (or no colour layout stated): grey.
            let mut rgb = vec![0f32; aw * ah * 3];
            rgb.par_chunks_mut(aw * 3).enumerate().for_each(|(y, row)| {
                for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    p.fill(level(area.x + x, area.y + y, 0));
                }
            });
            Ok(Linear { width: aw, height: ah, rgb, scale_y: 1.0 })
        }
        (_, 3 | 4) => {
            // Already full colour (linear DNG, small RAW): levels and white balance only.
            let mut rgb = vec![0f32; aw * ah * 3];
            rgb.par_chunks_mut(aw * 3).enumerate().for_each(|(y, row)| {
                for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    for (c, v) in p.iter_mut().enumerate() {
                        *v = level(area.x + x, area.y + y, c) * wb[c];
                    }
                }
            });
            clip_highlights(&mut rgb, wb);
            Ok(Linear { width: aw, height: ah, rgb, scale_y: 1.0 })
        }
        _ => Err(format!("RAW files with {cpp} samples per pixel are not supported.")),
    }
}

/// A sensor sample clipped in any colour is shown white rather than tinted: every colour is capped at the
/// level where the weakest white-balance gain clips (no pink or green highlights).
fn clip_highlights(rgb: &mut [f32], wb: [f32; 3]) {
    let cap = wb.iter().copied().fold(f32::MAX, f32::min);
    rgb.par_iter_mut().for_each(|v| *v = v.min(cap) / cap);
}

/// Each cell of the colour pattern (2 × 2 for Bayer, 3 × 3 for X-Trans) becomes one pixel with the mean of
/// each colour in it.
fn merge_cells(s: &[f32], w: usize, h: usize, cfa: &craft_raw::Cfa) -> (usize, usize, Vec<f32>) {
    let cell = if cfa.is_bayer() { 2 } else if cfa.width.is_multiple_of(3) && cfa.height.is_multiple_of(3) { 3 } else { 2 };
    let (ow, oh) = ((w / cell).max(1), (h / cell).max(1));
    let mut rgb = vec![0f32; ow * oh * 3];
    rgb.par_chunks_mut(ow * 3).enumerate().for_each(|(oy, row)| {
        for (ox, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let (mut sum, mut n) = ([0f32; 3], [0u32; 3]);
            for dy in 0..cell {
                for dx in 0..cell {
                    let (x, y) = (ox * cell + dx, oy * cell + dy);
                    if x < w && y < h {
                        let c = cfa.color_at(x, y).min(2) as usize;
                        sum[c] += s[y * w + x];
                        n[c] += 1;
                    }
                }
            }
            for c in 0..3 {
                p[c] = if n[c] > 0 { sum[c] / n[c] as f32 } else { sum[1] / n[1].max(1) as f32 };
            }
        }
    });
    (ow, oh, rgb)
}

/// Bayer demosaic: gradient-corrected linear interpolation over a 5 × 5 window.
fn bayer(s: &[f32], w: usize, h: usize, cfa: &craft_raw::Cfa) -> Vec<f32> {
    let at = |x: isize, y: isize| -> f32 {
        // Mirror at the edges, keeping the colour layout (step by 2).
        let mx = if x < 0 { x.rem_euclid(2) } else if x >= w as isize { x - 2 * ((x - w as isize) / 2 + 1) } else { x };
        let my = if y < 0 { y.rem_euclid(2) } else if y >= h as isize { y - 2 * ((y - h as isize) / 2 + 1) } else { y };
        s[(my.clamp(0, h as isize - 1) as usize) * w + mx.clamp(0, w as isize - 1) as usize]
    };
    let mut rgb = vec![0f32; w * h * 3];
    rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        let yi = y as isize;
        for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let xi = x as isize;
            let c = cfa.color_at(x, y).min(2) as usize;
            let v = |dx: isize, dy: isize| at(xi + dx, yi + dy);
            let centre = v(0, 0);
            let cross = v(-1, 0) + v(1, 0) + v(0, -1) + v(0, 1);
            let far = v(-2, 0) + v(2, 0) + v(0, -2) + v(0, 2);
            let diag = v(-1, -1) + v(1, -1) + v(-1, 1) + v(1, 1);
            let horiz = v(-1, 0) + v(1, 0);
            let vert = v(0, -1) + v(0, 1);
            let far_h = v(-2, 0) + v(2, 0);
            let far_v = v(0, -2) + v(0, 2);
            // Green at a red or blue site.
            let g_at_rb = (4.0 * centre + 2.0 * cross - far) / 8.0;
            // Red/blue at a green site, the colour in this row (h) or this column (v).
            let rb_row = (5.0 * centre + 4.0 * horiz - far_h - diag + 0.5 * far_v) / 8.0;
            let rb_col = (5.0 * centre + 4.0 * vert - far_v - diag + 0.5 * far_h) / 8.0;
            // Blue at a red site and red at a blue site.
            let rb_diag = (6.0 * centre + 2.0 * diag - 1.5 * far) / 8.0;
            let mut out = [0f32; 3];
            match c {
                1 => {
                    out[1] = centre;
                    // Which colour shares this row.
                    let row_colour = cfa.color_at(x + 1, y).min(2) as usize;
                    let other = 2 - row_colour;
                    out[row_colour] = rb_row;
                    out[other] = rb_col;
                }
                _ => {
                    out[c] = centre;
                    out[1] = g_at_rb;
                    out[2 - c] = rb_diag;
                }
            }
            for (o, v) in p.iter_mut().zip(out) {
                *o = v.max(0.0);
            }
        }
    });
    rgb
}

/// Any other colour layout (X-Trans): each missing colour is the mean of that colour in the 3 × 3 window
/// around the pixel, or 5 × 5 when the small window has none.
fn window_mean(s: &[f32], w: usize, h: usize, cfa: &craft_raw::Cfa) -> Vec<f32> {
    let mut rgb = vec![0f32; w * h * 3];
    rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let own = cfa.color_at(x, y).min(2) as usize;
            for r in [1isize, 2] {
                let (mut sum, mut n) = ([0f32; 3], [0u32; 3]);
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (xx, yy) = (x as isize + dx, y as isize + dy);
                        if xx < 0 || yy < 0 || xx >= w as isize || yy >= h as isize {
                            continue;
                        }
                        let c = cfa.color_at(xx as usize, yy as usize).min(2) as usize;
                        sum[c] += s[yy as usize * w + xx as usize];
                        n[c] += 1;
                    }
                }
                if n.iter().all(|&k| k > 0) || r == 2 {
                    for c in 0..3 {
                        p[c] = if c == own { s[y * w + x] } else { sum[c] / n[c].max(1) as f32 };
                    }
                    break;
                }
            }
        }
    });
    rgb
}

/// sRGB (D65) to XYZ.
const XYZ_FROM_SRGB: [[f64; 3]; 3] =
    [[0.412_456_4, 0.357_576_1, 0.180_437_5], [0.212_672_9, 0.715_152_2, 0.072_175_0], [0.019_333_9, 0.119_192_0, 0.950_304_1]];

/// For cameras without colour data: a general camera-to-sRGB matrix (rows add up to 1, so white stays
/// white). Sensor colours overlap more than sRGB's, so it pulls them apart a little.
const GENERAL: [[f32; 3]; 3] = [[1.70, -0.55, -0.15], [-0.20, 1.55, -0.35], [0.02, -0.52, 1.50]];

/// sRGB display value (0..1) to linear light.
fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The camera's own colours and brightness, learned from the preview picture the camera put in the file:
/// a camera-to-sRGB matrix (rows adding up to 1, so white stays white) fitted to the preview's colours,
/// and the gain that gives our picture the preview's middle brightness. `None` when there is no usable
/// preview (missing, tiny, another shape) or the fit is not trustworthy.
fn fit_to_preview(bytes: &[u8], lin: &Linear) -> Option<([[f32; 3]; 3], f32)> {
    match fit_inner(bytes, lin) {
        Ok(f) => Some(f),
        Err(why) => {
            if std::env::var_os("FV_RAW_DEBUG").is_some() {
                eprintln!("preview fit not used: {why}");
            }
            None
        }
    }
}

fn fit_inner(bytes: &[u8], lin: &Linear) -> Result<([[f32; 3]; 3], f32), String> {
    let jpeg = craft_raw::embedded_jpeg_preview_covering(bytes, 640).or_else(|| craft_raw::embedded_jpeg_preview(bytes)).ok_or("no preview")?;
    let prev = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?.to_rgb8();
    let (pw, ph) = (prev.width() as usize, prev.height() as usize);
    let (w, h) = (lin.width, lin.height);
    let aspect = |a: usize, b: usize| a as f64 / b.max(1) as f64;
    if pw < 320 || w < 64 || h < 64 || (aspect(pw, ph) / aspect(w, h) - 1.0).abs() > 0.03 {
        return Err(format!("preview {pw}x{ph}, picture {w}x{h}"));
    }
    // Box averages on a common grid.
    const GX: usize = 48;
    let gy = ((GX as f64 * h as f64 / w as f64).round() as usize).clamp(16, 96);
    let cell = |gx: usize, gy_: usize, iw: usize, ih: usize| {
        let (x0, x1) = (gx * iw / GX, ((gx + 1) * iw / GX).max(gx * iw / GX + 1));
        let (y0, y1) = (gy_ * ih / gy, ((gy_ + 1) * ih / gy).max(gy_ * ih / gy + 1));
        (x0, x1.min(iw), y0, y1.min(ih))
    };
    let mut cam = Vec::new();
    let mut tgt = Vec::new();
    for j in 0..gy {
        for i in 0..GX {
            let (x0, x1, y0, y1) = cell(i, j, w, h);
            let (mut c, mut cmax, mut n) = ([0f64; 3], 0f32, 0f64);
            for y in y0..y1 {
                for p in lin.rgb[(y * w + x0) * 3..(y * w + x1) * 3].chunks_exact(3) {
                    for k in 0..3 {
                        c[k] += f64::from(p[k]);
                    }
                    cmax = cmax.max(p[0]).max(p[1]).max(p[2]);
                    n += 1.0;
                }
            }
            let (x0, x1, y0, y1) = cell(i, j, pw, ph);
            let (mut t, mut tn, mut tmin, mut tmax) = ([0f64; 3], 0f64, 1f32, 0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let q = prev.get_pixel(x as u32, y as u32).0;
                    for k in 0..3 {
                        let v = f32::from(q[k]) / 255.0;
                        tmin = tmin.min(v);
                        tmax = tmax.max(v);
                        t[k] += f64::from(srgb_to_linear(v));
                    }
                    tn += 1.0;
                }
            }
            // Mid-tones only: nothing clipped in the sensor data or the preview, nothing near black.
            if n == 0.0 || tn == 0.0 || cmax >= 0.95 || tmin < 0.06 || tmax > 0.94 {
                continue;
            }
            cam.push(c.map(|v| v / n));
            tgt.push(t.map(|v| v / tn));
        }
    }
    if cam.len() < 60 {
        return Err(format!("{} usable cells", cam.len()));
    }
    // Colour only: each cell scaled to a total of 1 (the camera's tone curve changes brightness, not hue).
    let unit = |v: [f64; 3]| {
        let s = v[0] + v[1] + v[2];
        (s > 1e-6).then(|| v.map(|x| x / s))
    };
    let pairs: Vec<([f64; 3], [f64; 3])> =
        cam.iter().zip(&tgt).filter_map(|(c, t)| Some((unit(*c)?, unit(*t)?))).collect();
    // Least squares for each output channel: AᵀA x = Aᵀb.
    let mut ata = [[0f64; 3]; 3];
    let mut atb = [[0f64; 3]; 3];
    for (c, t) in &pairs {
        for a in 0..3 {
            for b in 0..3 {
                ata[a][b] += c[a] * c[b];
            }
            for r in 0..3 {
                atb[r][a] += c[a] * t[r];
            }
        }
    }
    let inv = invert(&ata).ok_or("singular")?;
    let mut m = [[0f64; 3]; 3];
    for r in 0..3 {
        for a in 0..3 {
            m[r][a] = (0..3).map(|b| inv[a][b] * atb[r][b]).sum();
        }
        // White stays white: spread the row's excess over its three entries.
        let excess = (m[r].iter().sum::<f64>() - 1.0) / 3.0;
        m[r].iter_mut().for_each(|v| *v -= excess);
    }
    // Trust it only when it looks like a camera matrix and explains the preview well.
    let sane = (0..3).all(|r| (0.6..4.0).contains(&m[r][r]) && m[r].iter().all(|v| v.abs() < 3.0));
    let err = pairs
        .iter()
        .map(|(c, t)| {
            (0..3).map(|r| ((0..3).map(|a| m[r][a] * c[a]).sum::<f64>() - t[r]).abs()).fold(0.0, f64::max)
        })
        .sum::<f64>()
        / pairs.len() as f64;
    if !sane || err > 0.04 {
        return Err(format!("matrix {m:?}, error {err:.4}"));
    }
    let m32 = m.map(|r| r.map(|v| v as f32));
    // Brightness: the gain that puts our median brightness where the preview has it.
    let luma = |v: [f32; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    let mut ours: Vec<f32> = cam
        .iter()
        .map(|c| {
            let c = c.map(|v| v as f32);
            luma([0, 1, 2].map(|r| m32[r][0] * c[0] + m32[r][1] * c[1] + m32[r][2] * c[2])).max(0.0)
        })
        .collect();
    let mut theirs: Vec<f32> =
        tgt.iter().map(|t| luma(t.map(|v| v as f32))).map(|y| if y <= 0.003_130_8 { y * 12.92 } else { 1.055 * y.powf(1.0 / 2.4) - 0.055 }).collect();
    ours.sort_by(f32::total_cmp);
    theirs.sort_by(f32::total_cmp);
    let (mo, mt) = (ours[ours.len() / 2], theirs[theirs.len() / 2]);
    // finish(mo · g) = mt, by halving the range of g (finish rises steadily).
    let (mut lo, mut hi) = (0.5f32, 4.0f32);
    for _ in 0..30 {
        let g = (lo * hi).sqrt();
        if finish(mo * g) < mt { lo = g } else { hi = g }
    }
    Ok((m32, (lo * hi).sqrt()))
}

/// White-balanced camera RGB to linear sRGB.
fn to_srgb_matrix(raw: &craft_raw::RawImage) -> [[f32; 3]; 3] {
    // The matrix for daylight when the file has two (Exif light source 21 = D65, 17 = standard light B …).
    let c = &raw.color;
    let pick = [0usize, 1]
        .into_iter()
        .filter(|&i| c.color_matrix[i].is_some())
        .min_by_key(|&i| match c.illuminant[i] {
            21 | 20 | 23 | 9 => 0, // D65, D55, D50, fine weather
            _ => 1 + i as u32,
        })
        .and_then(|i| c.color_matrix[i]);
    let Some(cm) = pick else { return GENERAL };
    // Camera from sRGB, each row scaled so sRGB white gives camera values of 1 (white balance is done).
    let mut cam_from_srgb = mul(&cm, &XYZ_FROM_SRGB);
    for row in &mut cam_from_srgb {
        let sum: f64 = row.iter().sum();
        if sum.abs() < 1e-9 {
            return GENERAL;
        }
        row.iter_mut().for_each(|v| *v /= sum);
    }
    let Some(inv) = invert(&cam_from_srgb) else { return GENERAL };
    let mut out = [[0f32; 3]; 3];
    for (o, r) in out.iter_mut().zip(inv) {
        for (o, v) in o.iter_mut().zip(r) {
            *o = v as f32;
        }
    }
    if out.iter().flatten().all(|v| v.is_finite() && v.abs() < 20.0) { out } else { GENERAL }
}

fn mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

fn invert(m: &[[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-12 {
        return None;
    }
    let d = 1.0 / det;
    Some([
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * d,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * d,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * d,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * d,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * d,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * d,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * d,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * d,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * d,
        ],
    ])
}

/// Linear light to a display value: highlights bend softly towards white, the sRGB curve, then a gentle
/// S-curve for the contrast a camera picture usually has.
fn finish(v: f32) -> f32 {
    let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
    // Soft shoulder above 0.75.
    const K: f32 = 0.75;
    let t = if v <= K { v } else { K + (1.0 - K) * (1.0 - (-(v - K) / (1.0 - K)).exp()) };
    let g = if t <= 0.003_130_8 { t * 12.92 } else { 1.055 * t.powf(1.0 / 2.4) - 0.055 };
    let s = g * g * (3.0 - 2.0 * g);
    (g + 0.3 * (s - g)).clamp(0.0, 1.0)
}

/// Turn upright by an Exif orientation code.
fn orient(img: image::RgbaImage, o: u16) -> image::RgbaImage {
    use image::imageops::*;
    match o {
        2 => flip_horizontal(&img),
        3 => rotate180(&img),
        4 => flip_vertical(&img),
        5 => flip_horizontal(&rotate90(&img)),
        6 => rotate90(&img),
        7 => flip_horizontal(&rotate270(&img)),
        8 => rotate270(&img),
        _ => img,
    }
}

#[cfg(test)]
#[allow(clippy::needless_range_loop, clippy::useless_vec)]
mod tests {
    use super::*;

    #[test]
    fn finish_keeps_black_and_white_and_rises() {
        assert_eq!(finish(0.0), 0.0);
        assert!(finish(10.0) > 0.99);
        let mut last = -1.0;
        for i in 0..=200 {
            let v = finish(i as f32 / 100.0);
            assert!(v >= last, "never darker for more light");
            last = v;
        }
        assert!(finish(f32::NAN) == 0.0);
    }

    #[test]
    fn inverse_matrix_undoes_the_matrix() {
        let inv = invert(&XYZ_FROM_SRGB).unwrap();
        let id = mul(&XYZ_FROM_SRGB, &inv);
        for i in 0..3 {
            for j in 0..3 {
                assert!((id[i][j] - if i == j { 1.0 } else { 0.0 }).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn general_matrix_keeps_white() {
        for r in GENERAL {
            assert!((r.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }

    /// A flat grey Bayer picture comes out grey in every colour, at every pixel (edges too).
    #[test]
    fn bayer_of_flat_grey_is_flat_grey() {
        let cfa = craft_raw::Cfa::bayer("RGGB").unwrap();
        let (w, h) = (9, 7);
        let rgb = bayer(&vec![0.4; w * h], w, h, &cfa);
        assert!(rgb.iter().all(|v| (v - 0.4).abs() < 1e-5), "{rgb:?}");
        let rgb = window_mean(&vec![0.4; 36], 6, 6, &craft_raw::Cfa::xtrans());
        assert!(rgb.iter().all(|v| (v - 0.4).abs() < 1e-5));
        let (_, _, rgb) = merge_cells(&vec![0.4; 36], 6, 6, &craft_raw::Cfa::xtrans());
        assert!(rgb.iter().all(|v| (v - 0.4).abs() < 1e-5));
    }

    /// A red-only scene: red sites lit, the rest dark, gives red pixels.
    #[test]
    fn bayer_keeps_colour() {
        let cfa = craft_raw::Cfa::bayer("GRBG").unwrap();
        let (w, h) = (8, 8);
        let s: Vec<f32> = (0..w * h).map(|i| if cfa.color_at(i % w, i / w) == 0 { 0.8 } else { 0.0 }).collect();
        let rgb = bayer(&s, w, h, &cfa);
        let p = &rgb[(4 * w + 4) * 3..(4 * w + 4) * 3 + 3];
        assert!(p[0] > 0.5 && p[1] < 0.1 && p[2] < 0.1, "{p:?}");
    }

    #[test]
    fn non_raw_bytes_are_not_raw() {
        assert!(!is_raw(b"\x89PNG\r\n\x1a\n0000"));
        assert!(develop(b"not a raw file", 100).is_err());
    }
}
