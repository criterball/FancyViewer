//! The graphic controls of "Colour and light": a live histogram, the curves graph (drag points on the curve,
//! per channel), levels with markers under the histogram, colour-balance wheels and sliders whose track shows
//! what they do (dark to light, blue to yellow …).
//!
//! Each control changes the `Adjust` it is given and returns `true` when it changed something.

use crate::colors;
use crate::histo::Histo;
use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use fv_adjust::Adjust;

/// Which curve the curves graph shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Chan {
    #[default]
    Rgb,
    R,
    G,
    B,
}

impl Chan {
    pub const ALL: [(Chan, &'static str); 4] =
        [(Chan::Rgb, "RGB"), (Chan::R, "Red"), (Chan::G, "Green"), (Chan::B, "Blue")];

    fn colour(self) -> Color32 {
        match self {
            Chan::Rgb => Color32::from_gray(230),
            Chan::R => Color32::from_rgb(240, 80, 80),
            Chan::G => Color32::from_rgb(90, 210, 110),
            Chan::B => Color32::from_rgb(90, 150, 255),
        }
    }

    pub fn points(self, a: &mut Adjust) -> &mut Vec<[f64; 2]> {
        match self {
            Chan::Rgb => &mut a.points,
            Chan::R => &mut a.points_r,
            Chan::G => &mut a.points_g,
            Chan::B => &mut a.points_b,
        }
    }
}

const BG: Color32 = Color32::from_rgb(18, 19, 22);
const GRID: Color32 = Color32::from_rgb(52, 55, 60);

/// The bars of one histogram channel in `r`, scaled so one huge spike does not flatten the rest.
fn bars(p: &egui::Painter, r: Rect, data: &[u32; 256], col: Color32) {
    let mut s: Vec<u32> = data.to_vec();
    s.sort_unstable();
    let top = s[(s.len() as f32 * 0.995) as usize].max(1) as f32;
    let w = r.width() / 256.0;
    for (i, &v) in data.iter().enumerate() {
        let h = r.height() * (v as f32 / top).min(1.0);
        if h > 0.0 {
            let x = r.min.x + i as f32 * w;
            p.rect_filled(Rect::from_min_max(pos2(x, r.max.y - h), pos2(x + w + 0.5, r.max.y)), 0.0, col);
        }
    }
}

/// The live histogram of the edited picture (red, green and blue on top of each other).
pub fn histogram(ui: &mut egui::Ui, h: Option<&Histo>) {
    let w = ui.available_width().min(320.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 90.0), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 4.0, BG);
    match h {
        Some(h) => {
            let inner = r.shrink(3.0);
            bars(&p, inner, &h.r, Color32::from_rgba_unmultiplied(230, 60, 60, 110));
            bars(&p, inner, &h.g, Color32::from_rgba_unmultiplied(60, 200, 80, 110));
            bars(&p, inner, &h.b, Color32::from_rgba_unmultiplied(70, 120, 255, 110));
        }
        None => {
            p.text(r.center(), Align2::CENTER_CENTER, "…", FontId::proportional(14.0), colors::MUTED);
        }
    }
}

// ------------------------------------------------------------------ curves

/// The curve graph for one channel: click on the graph to add a point, drag a point to move it, double-click a
/// point (or drag it off the graph) to remove it. The end points can be moved but not removed.
pub fn curve(ui: &mut egui::Ui, a: &mut Adjust, chan: Chan, h: Option<&Histo>) -> bool {
    let size = ui.available_width().min(300.0);
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click_and_drag());
    let id = resp.id.with(chan as u8);
    let points = chan.points(a);
    let mut pts: Vec<[f64; 2]> = if points.len() >= 2 { points.clone() } else { vec![[0.0, 0.0], [1.0, 1.0]] };
    pts.sort_by(|p, q| p[0].total_cmp(&q[0]));
    let to_scr = |q: [f64; 2]| pos2(r.min.x + q[0] as f32 * r.width(), r.max.y - q[1] as f32 * r.height());
    let from_scr = |p: Pos2| {
        [((p.x - r.min.x) / r.width()).clamp(0.0, 1.0) as f64, ((r.max.y - p.y) / r.height()).clamp(0.0, 1.0) as f64]
    };
    let nearest = |pts: &[[f64; 2]], p: Pos2| {
        pts.iter()
            .enumerate()
            .map(|(i, q)| (i, to_scr(*q).distance(p)))
            .filter(|(_, d)| *d < 10.0)
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(i, _)| i)
    };
    let mut changed = false;
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(id)).flatten();
    let ptr = resp.interact_pointer_pos().or(resp.hover_pos());

    if resp.double_clicked()
        && let Some(i) = ptr.and_then(|p| nearest(&pts, p))
        && i != 0
        && i != pts.len() - 1
    {
        pts.remove(i);
        changed = true;
        dragging = None;
    } else if resp.drag_started()
        && let Some(p) = ptr
    {
        dragging = nearest(&pts, p).or_else(|| {
            // A new point where the drag starts, sitting on the curve.
            let x = from_scr(p)[0];
            let y = fv_adjust::eval_points(&pts, &[x])[0];
            if pts.len() >= 16 || pts.iter().any(|q| (q[0] - x).abs() < 0.02) {
                return None;
            }
            pts.push([x, y]);
            pts.sort_by(|p, q| p[0].total_cmp(&q[0]));
            changed = true;
            pts.iter().position(|q| q[0] == x)
        });
    } else if resp.clicked()
        && let Some(p) = ptr
        && nearest(&pts, p).is_none()
    {
        let x = from_scr(p)[0];
        if pts.len() < 16 && !pts.iter().any(|q| (q[0] - x).abs() < 0.02) {
            let y = fv_adjust::eval_points(&pts, &[x])[0];
            pts.push([x, y]);
            pts.sort_by(|p, q| p[0].total_cmp(&q[0]));
            changed = true;
        }
    }
    if resp.dragged()
        && let (Some(i), Some(p)) = (dragging, resp.interact_pointer_pos())
        && i < pts.len()
    {
        let last = pts.len() - 1;
        let off = !r.expand(24.0).contains(p);
        if off && i != 0 && i != last {
            // Dragged off the graph: the point goes, like in other photo editors.
            pts.remove(i);
            dragging = None;
        } else {
            let mut q = from_scr(p);
            let lo = if i == 0 { 0.0 } else { pts[i - 1][0] + 0.01 };
            let hi = if i == last { 1.0 } else { pts[i + 1][0] - 0.01 };
            q[0] = q[0].clamp(lo, hi.max(lo));
            pts[i] = q;
        }
        changed = true;
    }
    if resp.drag_stopped() {
        dragging = None;
    }
    ui.data_mut(|d| d.insert_temp(id, dragging));

    // ---- drawing
    let p = ui.painter_at(r.expand(4.0));
    p.rect_filled(r, 3.0, BG);
    if let Some(h) = h {
        let data = match chan {
            Chan::Rgb => &h.l,
            Chan::R => &h.r,
            Chan::G => &h.g,
            Chan::B => &h.b,
        };
        bars(&p, r, data, chan.colour().gamma_multiply(0.22));
    }
    for k in 1..4 {
        let t = k as f32 / 4.0;
        p.line_segment(
            [pos2(r.min.x + r.width() * t, r.min.y), pos2(r.min.x + r.width() * t, r.max.y)],
            Stroke::new(1.0, GRID),
        );
        p.line_segment(
            [pos2(r.min.x, r.min.y + r.height() * t), pos2(r.max.x, r.min.y + r.height() * t)],
            Stroke::new(1.0, GRID),
        );
    }
    p.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.0, GRID.gamma_multiply(1.6)));
    let xs: Vec<f64> = (0..=128).map(|i| i as f64 / 128.0).collect();
    let ys = fv_adjust::eval_points(&pts, &xs);
    let line: Vec<Pos2> = xs.iter().zip(&ys).map(|(&x, &y)| to_scr([x, y])).collect();
    p.add(Shape::line(line, Stroke::new(2.0, chan.colour())));
    let hover = ptr.and_then(|q| nearest(&pts, q));
    for (i, q) in pts.iter().enumerate() {
        let c = to_scr(*q);
        let on = Some(i) == dragging || Some(i) == hover;
        let sq = Rect::from_center_size(c, vec2(9.0, 9.0));
        p.rect_filled(sq, 1.0, if on { chan.colour() } else { BG });
        p.rect_stroke(sq, 1.0, Stroke::new(1.5, chan.colour()), egui::StrokeKind::Middle);
    }
    if let Some(i) = dragging.filter(|&i| i < pts.len()) {
        let q = pts[i];
        let t = format!("In {}  →  Out {}", (q[0] * 255.0).round(), (q[1] * 255.0).round());
        p.text(r.min + vec2(6.0, 4.0), Align2::LEFT_TOP, t, FontId::proportional(12.0), colors::TEXT);
    }
    let points = chan.points(a);
    if changed {
        *points = pts;
    }
    changed
}

// ------------------------------------------------------------------ levels

/// Levels: the brightness histogram with markers for the input black point, the midtones (gamma) and the
/// white point, and a bar below with the output black and white. Double-click resets.
pub fn levels(ui: &mut egui::Ui, a: &mut Adjust, h: Option<&Histo>) -> bool {
    let w = ui.available_width().min(300.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 176.0), Sense::click_and_drag());
    let plot = Rect::from_min_size(r.min, vec2(w, 110.0));
    let in_bar = Rect::from_min_size(pos2(r.min.x, plot.max.y + 2.0), vec2(w, 16.0));
    let out_grad = Rect::from_min_size(pos2(r.min.x, in_bar.max.y + 22.0), vec2(w, 10.0));
    let out_bar = Rect::from_min_size(pos2(r.min.x, out_grad.max.y), vec2(w, 16.0));
    let x_of = |v: f64| r.min.x + v as f32 * w;
    let v_of = |x: f32| ((x - r.min.x) / w).clamp(0.0, 1.0) as f64;
    let gamma_pos = |a: &Adjust| a.in_black + (a.in_white - a.in_black) * 0.5f64.powf(a.gamma);
    let id = resp.id;
    let mut active: u8 = ui.data(|d| d.get_temp(id)).unwrap_or(0);
    let before = a.clone();
    if resp.double_clicked() {
        (a.in_black, a.gamma, a.in_white, a.out_black, a.out_white) = (0.0, 1.0, 1.0, 0.0, 1.0);
        active = 0;
    } else if resp.drag_started()
        && let Some(p) = resp.interact_pointer_pos()
    {
        // The nearest marker in the row that was grabbed.
        let pick = |cands: &[(u8, f64)]| {
            cands.iter().min_by(|x, y| (x_of(x.1) - p.x).abs().total_cmp(&(x_of(y.1) - p.x).abs())).map(|c| c.0)
        };
        active = if p.y > out_grad.min.y - 4.0 {
            pick(&[(4, a.out_black), (5, a.out_white)]).unwrap_or(0)
        } else {
            pick(&[(1, a.in_black), (2, gamma_pos(a)), (3, a.in_white)]).unwrap_or(0)
        };
    }
    if resp.dragged()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let v = v_of(p.x);
        match active {
            1 => a.in_black = v.min(a.in_white - 0.04),
            3 => a.in_white = v.max(a.in_black + 0.04),
            2 => {
                let f = ((v - a.in_black) / (a.in_white - a.in_black)).clamp(0.01, 0.99);
                a.gamma = (f.ln() / 0.5f64.ln()).clamp(0.1, 9.99);
            }
            4 => a.out_black = v.min(a.out_white - 0.04),
            5 => a.out_white = v.max(a.out_black + 0.04),
            _ => {}
        }
    }
    if resp.drag_stopped() {
        active = 0;
    }
    ui.data_mut(|d| d.insert_temp(id, active));

    let p = ui.painter_at(r.expand(6.0));
    p.rect_filled(plot, 3.0, BG);
    if let Some(h) = h {
        bars(&p, plot.shrink(2.0), &h.l, Color32::from_gray(170));
    }
    // The part outside the input points becomes pure black / white: shade it.
    p.rect_filled(
        Rect::from_min_max(plot.min, pos2(x_of(a.in_black), plot.max.y)),
        0.0,
        Color32::from_black_alpha(120),
    );
    p.rect_filled(
        Rect::from_min_max(pos2(x_of(a.in_white), plot.min.y), plot.max),
        0.0,
        Color32::from_black_alpha(120),
    );
    let tri = |x: f32, top: f32, fill: Color32, on: bool| {
        let pts = vec![pos2(x, top), pos2(x - 7.0, top + 12.0), pos2(x + 7.0, top + 12.0)];
        p.add(Shape::convex_polygon(
            pts,
            fill,
            Stroke::new(if on { 2.0 } else { 1.0 }, if on { colors::ACCENT } else { Color32::from_gray(140) }),
        ));
    };
    tri(x_of(a.in_black), in_bar.min.y + 2.0, Color32::BLACK, active == 1);
    tri(x_of(gamma_pos(a)), in_bar.min.y + 2.0, Color32::from_gray(128), active == 2);
    tri(x_of(a.in_white), in_bar.min.y + 2.0, Color32::WHITE, active == 3);
    let txt = format!("Input  {}   {:.2}   {}", (a.in_black * 255.0).round(), a.gamma, (a.in_white * 255.0).round());
    p.text(pos2(r.min.x, in_bar.max.y + 3.0), Align2::LEFT_TOP, txt, FontId::proportional(12.0), colors::MUTED);
    gradient(&p, out_grad, &[Color32::BLACK, Color32::WHITE]);
    tri(x_of(a.out_black), out_bar.min.y + 2.0, Color32::BLACK, active == 4);
    tri(x_of(a.out_white), out_bar.min.y + 2.0, Color32::WHITE, active == 5);
    let txt = format!("Output  {}  –  {}", (a.out_black * 255.0).round(), (a.out_white * 255.0).round());
    p.text(pos2(r.max.x, in_bar.max.y + 3.0), Align2::RIGHT_TOP, txt, FontId::proportional(12.0), colors::MUTED);
    *a != before
}

/// A left-to-right colour gradient through `stops`.
fn gradient(p: &egui::Painter, r: Rect, stops: &[Color32]) {
    let mut m = Mesh::default();
    let n = stops.len().max(2) - 1;
    for (i, c) in stops.iter().enumerate() {
        let x = r.min.x + r.width() * i as f32 / n as f32;
        m.colored_vertex(pos2(x, r.min.y), *c);
        m.colored_vertex(pos2(x, r.max.y), *c);
    }
    for i in 0..n as u32 {
        let k = i * 2;
        m.add_triangle(k, k + 1, k + 2);
        m.add_triangle(k + 1, k + 2, k + 3);
    }
    p.add(Shape::mesh(m));
}

// ------------------------------------------------------------------ colour balance wheels

/// The 2-D position of a colour-balance value ([red, green, blue] offsets, −100..100) in a wheel with red at the
/// right, green at the upper left and blue at the lower left.
fn wheel_pos(v: [f64; 3]) -> (f64, f64) {
    let x = (v[0] - (v[1] + v[2]) / 2.0) / 150.0;
    let y = (v[1] - v[2]) / 173.205;
    let len = x.hypot(y);
    if len > 1.0 { (x / len, y / len) } else { (x, y) }
}

fn wheel_value(x: f64, y: f64) -> [f64; 3] {
    [100.0 * x, -50.0 * x + 86.603 * y, -50.0 * x - 86.603 * y].map(|v| v.clamp(-100.0, 100.0))
}

fn hue(deg: f32, s: f32) -> Color32 {
    let c = egui::ecolor::Hsva::new(deg / 360.0, s, 0.85, 1.0);
    Color32::from(c)
}

/// One wheel; returns true when it changed.
fn wheel(ui: &mut egui::Ui, v: &mut [f64; 3], label: &str, size: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size + 18.0), Sense::click_and_drag());
    let c = pos2(r.center().x, r.min.y + size / 2.0);
    let rad = size / 2.0 - 4.0;
    let mut changed = false;
    if resp.double_clicked() {
        *v = [0.0; 3];
        changed = true;
    } else if (resp.dragged() || resp.clicked())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let (dx, dy) = ((p.x - c.x) / rad, (p.y - c.y) / rad);
        let len = dx.hypot(dy).max(1.0);
        *v = wheel_value((dx / len) as f64, (-dy / len) as f64);
        changed = true;
    }
    let p = ui.painter();
    let mut m = Mesh::default();
    m.colored_vertex(c, Color32::from_gray(110));
    let n = 72;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        m.colored_vertex(pos2(c.x + rad * a.cos(), c.y - rad * a.sin()), hue(a.to_degrees(), 0.75));
    }
    for i in 1..=n {
        m.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(m));
    p.circle_stroke(c, rad, Stroke::new(1.0, GRID));
    let (x, y) = wheel_pos(*v);
    let dot = pos2(c.x + rad * x as f32, c.y - rad * y as f32);
    p.line_segment([c, dot], Stroke::new(1.0, Color32::from_white_alpha(120)));
    p.circle_filled(dot, 5.0, Color32::WHITE);
    p.circle_stroke(dot, 5.0, Stroke::new(1.5, Color32::BLACK));
    p.text(pos2(r.center().x, r.max.y - 1.0), Align2::CENTER_BOTTOM, label, FontId::proportional(12.0), colors::MUTED);
    changed
}

/// Shadows, midtones and highlights wheels in one row. Drag the dot towards a colour to tint that tonal range;
/// the distance from the centre is the strength. Double-click a wheel to reset it.
pub fn balance(ui: &mut egui::Ui, a: &mut Adjust) -> bool {
    let size = ((ui.available_width() - 28.0) / 3.0).clamp(60.0, 96.0);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        changed |= wheel(ui, &mut a.balance_shadows, "Shadows", size);
        changed |= wheel(ui, &mut a.balance_midtones, "Midtones", size);
        changed |= wheel(ui, &mut a.balance_highlights, "Highlights", size);
    });
    changed
}

// ------------------------------------------------------------------ sliders with coloured tracks

/// The colours a slider's track shows, by the adjustment's key.
pub fn track(key: &str) -> Option<&'static [Color32]> {
    const DARK_LIGHT: &[Color32] = &[Color32::from_rgb(20, 20, 20), Color32::from_rgb(235, 235, 235)];
    const TEMP: &[Color32] =
        &[Color32::from_rgb(70, 130, 235), Color32::from_rgb(220, 220, 220), Color32::from_rgb(235, 195, 60)];
    const TINT: &[Color32] =
        &[Color32::from_rgb(70, 190, 90), Color32::from_rgb(220, 220, 220), Color32::from_rgb(205, 80, 205)];
    const SAT: &[Color32] = &[
        Color32::from_rgb(128, 128, 128),
        Color32::from_rgb(230, 80, 70),
        Color32::from_rgb(240, 200, 60),
        Color32::from_rgb(70, 190, 100),
        Color32::from_rgb(70, 130, 235),
    ];
    Some(match key {
        "exposure" | "contrast" | "highlights" | "shadows" | "whites" | "blacks" => DARK_LIGHT,
        "temp" => TEMP,
        "tint" => TINT,
        "vibrance" | "saturation" => SAT,
        _ => return None,
    })
}

/// A slider drawn on its colour track. Double-click resets it to `default`.
pub fn coloured_slider(
    ui: &mut egui::Ui,
    v: &mut f64,
    (min, max, default, step): (f64, f64, f64, f64),
    label: &str,
    stops: &[Color32],
) -> bool {
    let before = *v;
    ui.horizontal(|ui| {
        let lw = 86.0;
        ui.add_sized(vec2(lw, 18.0), egui::Label::new(egui::RichText::new(label).size(13.5)).truncate());
        let w = (ui.available_width() - 52.0).max(80.0);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::click_and_drag());
        let bar = Rect::from_center_size(r.center(), vec2(w, 6.0));
        let x_of = |v: f64| bar.min.x + ((v - min) / (max - min)) as f32 * bar.width();
        if resp.double_clicked() {
            *v = default;
        } else if (resp.dragged() || resp.clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            let t = ((p.x - bar.min.x) / bar.width()).clamp(0.0, 1.0) as f64;
            let raw = min + t * (max - min);
            *v = ((raw / step).round() * step).clamp(min, max);
        }
        let p = ui.painter();
        gradient(p, bar, stops);
        // A tick where the neutral value is.
        let z = x_of(default);
        p.line_segment(
            [pos2(z, bar.min.y - 3.0), pos2(z, bar.max.y + 3.0)],
            Stroke::new(1.0, Color32::from_white_alpha(90)),
        );
        let knob = pos2(x_of(*v), bar.center().y);
        let on = resp.hovered() || resp.dragged();
        p.circle_filled(knob, if on { 7.5 } else { 6.5 }, Color32::WHITE);
        p.circle_stroke(knob, 6.5, Stroke::new(1.0, Color32::from_gray(40)));
        let dp = if step < 0.1 {
            2
        } else if step < 1.0 {
            1
        } else {
            0
        };
        ui.label(egui::RichText::new(format!("{v:.dp$}")).size(12.5).color(colors::MUTED));
    });
    *v != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_round_trip() {
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (-0.5, 0.5), (0.2, -0.7)] {
            let (x2, y2) = wheel_pos(wheel_value(x, y));
            assert!((x - x2).abs() < 1e-3 && (y - y2).abs() < 1e-3, "{x},{y} -> {x2},{y2}");
        }
        // Full red: red up, green and blue down, nothing past the range.
        assert_eq!(wheel_value(1.0, 0.0).map(|v| v.round()), [100.0, -50.0, -50.0]);
    }
}
