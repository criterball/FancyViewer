//! Motion compensation: half-sample bilinear prediction and the quarter-sample filter of
//! ISO/IEC 14496-2 §7.6.2 (an 8-tap filter whose taps past the block edge are mirrored back into
//! the block), plus the IDCT.

/// One plane of a picture, sized to whole macroblocks; `w` × `h` is the visible part that
/// references are extended from.
#[derive(Clone)]
pub struct Plane {
    pub data: Vec<u8>,
    pub stride: usize,
    pub w: usize,
    pub h: usize,
}

impl Plane {
    pub fn new(stride: usize, rows: usize, w: usize, h: usize) -> Plane {
        Plane { data: vec![128; stride * rows], stride, w, h }
    }

    /// The `bw × bh` block whose top-left sample is at (x, y), of the whole plane or of one field
    /// (0 = the even rows, 1 = the odd rows). Outside the picture the edge samples repeat.
    #[inline]
    fn fetch(&self, x: isize, y: isize, bw: usize, bh: usize, field: Option<usize>, out: &mut [i32]) {
        let (f, step) = match field {
            Some(f) => (f, 2),
            None => (0, 1),
        };
        let w = self.w as isize;
        let h = ((self.h + step - 1 - f) / step).max(1) as isize;
        let row_of = |r: isize| (r.clamp(0, h - 1) as usize * step + f) * self.stride;
        if x >= 0 && x + bw as isize <= w {
            for j in 0..bh {
                let row = &self.data[row_of(y + j as isize) + x as usize..][..bw];
                for (o, &v) in out[j * bw..j * bw + bw].iter_mut().zip(row) {
                    *o = i32::from(v);
                }
            }
            return;
        }
        for j in 0..bh {
            let r = row_of(y + j as isize);
            for i in 0..bw {
                let xx = (x + i as isize).clamp(0, w - 1) as usize;
                out[j * bw + i] = i32::from(self.data[r + xx]);
            }
        }
    }
}

/// A block to predict: its top-left sample and size, in the plane or in one of its fields.
#[derive(Clone, Copy)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub field: Option<usize>,
}

impl Area {
    pub fn square(x: usize, y: usize, n: usize) -> Area {
        Area { x, y, w: n, h: n, field: None }
    }
}

/// Half-sample prediction of a block moved by a vector in half samples; `rc` = rounding control.
pub fn predict_half(src: &Plane, a: Area, mvx: i32, mvy: i32, rc: i32, out: &mut [u8]) {
    let (ix, iy) = (a.x as isize + (mvx >> 1) as isize, a.y as isize + (mvy >> 1) as isize);
    let (fx, fy) = (mvx & 1, mvy & 1);
    let (n, m) = (a.w, a.w + 1);
    let mut buf = [0i32; 17 * 17];
    src.fetch(ix, iy, m, a.h + 1, a.field, &mut buf[..m * (a.h + 1)]);
    for j in 0..a.h {
        for i in 0..n {
            let p = buf[j * m + i];
            let v = match (fx, fy) {
                (0, 0) => p,
                (1, 0) => (p + buf[j * m + i + 1] + 1 - rc) >> 1,
                (0, 1) => (p + buf[(j + 1) * m + i] + 1 - rc) >> 1,
                _ => (p + buf[j * m + i + 1] + buf[(j + 1) * m + i] + buf[(j + 1) * m + i + 1] + 2 - rc) >> 2,
            };
            out[j * n + i] = v as u8;
        }
    }
}

/// The 8-tap half-sample filter over `n + 1` samples `s` (stride `step`), taps past either end mirrored.
#[inline]
fn lowpass(s: &[i32], n: usize, step: usize, i: usize, rc: i32) -> i32 {
    let at = |k: isize| -> i32 {
        let k = if k < 0 {
            -k - 1
        } else if k > n as isize {
            2 * n as isize + 1 - k
        } else {
            k
        };
        s[k as usize * step]
    };
    let i = i as isize;
    let v = 20 * (at(i) + at(i + 1)) - 6 * (at(i - 1) + at(i + 2)) + 3 * (at(i - 2) + at(i + 3)) - (at(i - 3) + at(i + 4));
    ((v + 16 - rc) >> 5).clamp(0, 255)
}

/// Quarter-sample prediction of a block (8 or 16 wide, 8 or 16 high), vector in quarter samples.
pub fn predict_quarter(src: &Plane, a: Area, mvx: i32, mvy: i32, rc: i32, out: &mut [u8]) {
    let (ix, iy) = (a.x as isize + (mvx >> 2) as isize, a.y as isize + (mvy >> 2) as isize);
    let (fx, fy) = (mvx & 3, mvy & 3);
    let (bw, bh) = (a.w, a.h);
    let m = bw + 1;
    let mut full = [0i32; 17 * 17];
    src.fetch(ix, iy, m, bh + 1, a.field, &mut full[..m * (bh + 1)]);
    let avg = |p: i32, q: i32| (p + q + 1 - rc) >> 1;
    // Horizontal stage: bw columns at the horizontal quarter position, for all bh + 1 rows.
    let mut hz = [0i32; 17 * 16];
    for j in 0..=bh {
        let row = &full[j * m..j * m + m];
        for i in 0..bw {
            hz[j * bw + i] = match fx {
                0 => row[i],
                1 => avg(row[i], lowpass(row, bw, 1, i, rc)),
                2 => lowpass(row, bw, 1, i, rc),
                _ => avg(lowpass(row, bw, 1, i, rc), row[i + 1]),
            };
        }
    }
    // Vertical stage over those columns.
    for i in 0..bw {
        let col = &hz[i..];
        for j in 0..bh {
            let c = col[j * bw];
            let v = match fy {
                0 => c,
                1 => avg(c, lowpass(col, bh, bw, j, rc)),
                2 => lowpass(col, bh, bw, j, rc),
                _ => avg(lowpass(col, bh, bw, j, rc), col[(j + 1) * bw]),
            };
            out[j * bw + i] = v as u8;
        }
    }
}

/// `C(u)/2 · cos((2x+1)uπ/16)` as `[x][u]`.
fn basis() -> &'static [[f32; 8]; 8] {
    static B: std::sync::OnceLock<[[f32; 8]; 8]> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let mut m = [[0f32; 8]; 8];
        for (x, row) in m.iter_mut().enumerate() {
            for (u, v) in row.iter_mut().enumerate() {
                let c = if u == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                *v = (c / 2.0 * (((2 * x + 1) * u) as f64 * std::f64::consts::PI / 16.0).cos()) as f32;
            }
        }
        m
    })
}

/// In-place inverse DCT (raster order), rounded and saturated to [-256, 255].
pub fn idct(blk: &mut [i32; 64]) {
    if blk[1..].iter().all(|&c| c == 0) {
        let d = blk[0];
        let v = if d >= 0 { (d + 4) >> 3 } else { -((-d + 4) >> 3) };
        blk.fill(v.clamp(-256, 255));
        return;
    }
    let m = basis();
    let mut tmp = [[0f32; 8]; 8];
    for v in 0..8 {
        let r = &blk[v * 8..v * 8 + 8];
        if r.iter().all(|&c| c == 0) {
            continue;
        }
        for x in 0..8 {
            let mut s = 0f32;
            for u in 0..8 {
                s += m[x][u] * r[u] as f32;
            }
            tmp[v][x] = s;
        }
    }
    for x in 0..8 {
        for y in 0..8 {
            let mut s = 0f32;
            for v in 0..8 {
                s += m[y][v] * tmp[v][x];
            }
            blk[y * 8 + x] = (s.round() as i32).clamp(-256, 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp() -> Plane {
        let mut p = Plane::new(32, 32, 32, 32);
        for y in 0..32 {
            for x in 0..32 {
                p.data[y * 32 + x] = (x * 4 + y) as u8;
            }
        }
        p
    }

    #[test]
    fn whole_sample_vectors_copy() {
        let p = ramp();
        let mut a = [0u8; 64];
        let mut b = [0u8; 64];
        predict_half(&p, Area::square(8, 8, 8), 4, -2, 0, &mut a);
        predict_quarter(&p, Area::square(8, 8, 8), 8, -4, 0, &mut b);
        assert_eq!(a, b);
        assert_eq!(a[0], (10 * 4 + 7) as u8);
    }

    #[test]
    fn half_samples_of_a_ramp_are_between() {
        let p = ramp();
        let mut h = [0u8; 64];
        let mut q = [0u8; 64];
        predict_half(&p, Area::square(8, 8, 8), 1, 0, 0, &mut h);
        predict_quarter(&p, Area::square(8, 8, 8), 2, 0, 0, &mut q);
        // On a straight ramp both the bilinear and the 8-tap half sample sit half way.
        assert_eq!(h[9], (9 * 4 + 9 + 2) as u8);
        assert_eq!(q[9], h[9]);
    }

    #[test]
    fn idct_of_dc_is_flat() {
        let mut b = [0i32; 64];
        b[0] = 80;
        idct(&mut b);
        assert!(b.iter().all(|&v| v == 10));
        let mut b = [0i32; 64];
        b[0] = 80;
        b[1] = 1;
        idct(&mut b);
        assert!(b.iter().all(|&v| (9..=11).contains(&v)));
    }
}
