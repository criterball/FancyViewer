//! Colour edits: black and white, a negative, and fewer colours.
//!
//! - Black and white: each pixel's brightness as the eye sees it (Rec. 709 weights on the stored values), the
//!   same in red, green and blue, so the picture stays RGB and saves in any format.
//! - Invert: every colour turned into its opposite (a negative); transparency is kept.
//! - Fewer colours: a palette of at most `count` colours picked for this picture (median cut: the colour
//!   box with the widest spread is split at its middle until there are enough boxes, each box giving its
//!   average colour), then every pixel takes its nearest palette colour — with dithering, the rounding error
//!   is passed on to the neighbours (Floyd–Steinberg), so gradients look smooth instead of banded.
//!
//! 16-bit pictures keep 16 bits for black and white and invert; fewer colours works on 8 bits.

use crate::{ChannelLayout, Image, SampleType};

fn rgba_of(img: &Image) -> (ChannelLayout, SampleType) {
    let alpha =
        matches!(img.layout(), ChannelLayout::GrayA | ChannelLayout::Rgba | ChannelLayout::CmykA | ChannelLayout::LabA);
    let layout = if alpha { ChannelLayout::Rgba } else { ChannelLayout::Rgb };
    let sample = if img.sample_type() == SampleType::U8 { SampleType::U8 } else { SampleType::U16 };
    (layout, sample)
}

/// Apply `f` to each pixel's colour channels (values 0..=max), leaving alpha alone.
fn per_pixel(img: &Image, f: impl Fn(&mut [u32; 3], u32)) -> Result<Image, String> {
    let (layout, sample) = rgba_of(img);
    let n = layout.channels();
    let src = img.converted(layout, sample);
    let (w, h) = img.dimensions();
    let data = match sample {
        SampleType::U8 => {
            let mut d = src.data().to_vec();
            for px in d.chunks_exact_mut(n) {
                let mut c = [u32::from(px[0]), u32::from(px[1]), u32::from(px[2])];
                f(&mut c, 255);
                for i in 0..3 {
                    px[i] = c[i].min(255) as u8;
                }
            }
            d
        }
        _ => {
            let mut v: Vec<u16> = src.data().as_chunks::<2>().0.iter().map(|c| u16::from_ne_bytes(*c)).collect();
            for px in v.chunks_exact_mut(n) {
                let mut c = [u32::from(px[0]), u32::from(px[1]), u32::from(px[2])];
                f(&mut c, 65535);
                for i in 0..3 {
                    px[i] = c[i].min(65535) as u16;
                }
            }
            v.iter().flat_map(|s| s.to_ne_bytes()).collect()
        }
    };
    Ok(Image::from_raw(w, h, layout, sample, data)
        .map_err(crate::err)?
        .with_icc(img.icc.clone())
        .with_meta(img.meta.clone()))
}

pub fn grayscale(img: &Image) -> Result<Image, String> {
    per_pixel(img, |c, _| {
        let y = (2126 * c[0] + 7152 * c[1] + 722 * c[2] + 5000) / 10000;
        *c = [y; 3];
    })
}

pub fn invert(img: &Image) -> Result<Image, String> {
    per_pixel(img, |c, max| {
        for v in c.iter_mut() {
            *v = max - (*v).min(max);
        }
    })
}

/// At most `count` colours (2–256), optionally dithered.
pub fn fewer_colours(img: &Image, count: u16, dither: bool) -> Result<Image, String> {
    let count = usize::from(count.clamp(2, 256));
    let (layout, _) = rgba_of(img);
    let n = layout.channels();
    let src = img.converted(layout, SampleType::U8);
    let (w, h) = img.dimensions();
    let px: Vec<[u8; 3]> = src.data().chunks_exact(n).map(|p| [p[0], p[1], p[2]]).collect();
    let palette = median_cut(&px, count);
    let mut out = src.data().to_vec();
    if dither {
        // Error carried to the right on this row, and to the next row (as f32 per channel).
        let (wi, hi) = (w as usize, h as usize);
        let mut err_row = vec![[0f32; 3]; wi + 2];
        let mut err_next = vec![[0f32; 3]; wi + 2];
        for y in 0..hi {
            for x in 0..wi {
                let i = y * wi + x;
                let want = [0, 1, 2].map(|c| (f32::from(px[i][c]) + err_row[x + 1][c]).clamp(0.0, 255.0));
                let k = nearest(&palette, [want[0] as u8, want[1] as u8, want[2] as u8]);
                let got = palette[k];
                for c in 0..3 {
                    out[i * n + c] = got[c];
                    let e = want[c] - f32::from(got[c]);
                    err_row[x + 2][c] += e * 7.0 / 16.0;
                    err_next[x][c] += e * 3.0 / 16.0;
                    err_next[x + 1][c] += e * 5.0 / 16.0;
                    err_next[x + 2][c] += e / 16.0;
                }
            }
            std::mem::swap(&mut err_row, &mut err_next);
            err_next.iter_mut().for_each(|e| *e = [0.0; 3]);
        }
    } else {
        // The same colour always maps to the same palette entry: remember the answers.
        let mut seen: std::collections::HashMap<[u8; 3], usize> = std::collections::HashMap::new();
        for (i, p) in px.iter().enumerate() {
            let k = *seen.entry(*p).or_insert_with(|| nearest(&palette, *p));
            out[i * n..i * n + 3].copy_from_slice(&palette[k]);
        }
    }
    Ok(Image::from_raw(w, h, layout, SampleType::U8, out)
        .map_err(crate::err)?
        .with_icc(img.icc.clone())
        .with_meta(img.meta.clone()))
}

fn nearest(pal: &[[u8; 3]], c: [u8; 3]) -> usize {
    let d = |p: &[u8; 3]| {
        let dr = i32::from(p[0]) - i32::from(c[0]);
        let dg = i32::from(p[1]) - i32::from(c[1]);
        let db = i32::from(p[2]) - i32::from(c[2]);
        // Green counts most, blue least (roughly how the eye weighs them).
        3 * dr * dr + 4 * dg * dg + 2 * db * db
    };
    (0..pal.len()).min_by_key(|&i| d(&pal[i])).unwrap_or(0)
}

/// Pick up to `count` colours that represent `px` well.
fn median_cut(px: &[[u8; 3]], count: usize) -> Vec<[u8; 3]> {
    // Count each distinct colour once (with its weight); big pictures are sampled (about 2 million pixels).
    let step = (px.len() / 2_000_000).max(1);
    let mut hist: std::collections::HashMap<[u8; 3], u32> = std::collections::HashMap::new();
    for p in px.iter().step_by(step) {
        *hist.entry(*p).or_insert(0) += 1;
    }
    let mut colours: Vec<([u8; 3], u32)> = hist.into_iter().collect();
    if colours.len() <= count {
        return colours.into_iter().map(|c| c.0).collect();
    }
    // Boxes as ranges of `colours`.
    let mut boxes: Vec<(usize, usize)> = vec![(0, colours.len())];
    while boxes.len() < count {
        // The box with the widest spread in any channel (and more than one colour) is split next.
        let spread = |b: &(usize, usize), colours: &[([u8; 3], u32)]| -> (u8, usize) {
            let s = &colours[b.0..b.1];
            (0..3)
                .map(|c| {
                    let (lo, hi) = s.iter().fold((255u8, 0u8), |(lo, hi), x| (lo.min(x.0[c]), hi.max(x.0[c])));
                    (hi - lo, c)
                })
                .max()
                .unwrap_or((0, 0))
        };
        let Some((bi, (range, ch))) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.1 - b.0 > 1)
            .map(|(i, b)| (i, spread(b, &colours)))
            .max_by_key(|(_, (r, _))| *r)
        else {
            break;
        };
        if range == 0 {
            break;
        }
        let (a, b) = boxes[bi];
        colours[a..b].sort_unstable_by_key(|x| x.0[ch]);
        // Split where half of the pixels (by weight) are on each side.
        let total: u64 = colours[a..b].iter().map(|x| u64::from(x.1)).sum();
        let mut acc = 0u64;
        let mut cut = a + 1;
        for (i, x) in colours[a..b].iter().enumerate() {
            acc += u64::from(x.1);
            if acc * 2 >= total {
                cut = (a + i + 1).clamp(a + 1, b - 1);
                break;
            }
        }
        boxes[bi] = (a, cut);
        boxes.push((cut, b));
    }
    boxes
        .iter()
        .map(|&(a, b)| {
            let s = &colours[a..b];
            let wsum: u64 = s.iter().map(|x| u64::from(x.1)).sum::<u64>().max(1);
            [0, 1, 2].map(|c| (s.iter().map(|x| u64::from(x.0[c]) * u64::from(x.1)).sum::<u64>() / wsum) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient() -> Image {
        let (w, h) = (64u32, 32u32);
        let d: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 4) as u8, (i / w * 8) as u8, 200]).collect();
        Image::from_raw(w, h, ChannelLayout::Rgb, SampleType::U8, d).unwrap()
    }

    fn distinct(img: &Image) -> usize {
        let n = img.layout().channels();
        img.data().chunks_exact(n).map(|p| [p[0], p[1], p[2]]).collect::<std::collections::HashSet<_>>().len()
    }

    #[test]
    fn black_and_white_has_no_colour_left() {
        let g = grayscale(&gradient()).unwrap();
        assert!(g.data().as_chunks::<3>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    }

    #[test]
    fn inverting_twice_gives_the_picture_back() {
        let a = gradient();
        let b = invert(&invert(&a).unwrap()).unwrap();
        assert_eq!(a.data(), b.data());
        assert_ne!(invert(&a).unwrap().data(), a.data());
    }

    #[test]
    fn fewer_colours_keeps_within_the_count() {
        let a = gradient();
        assert!(distinct(&a) > 256);
        for (n, dither) in [(256, false), (16, false), (16, true), (4, true), (2, false)] {
            let b = fewer_colours(&a, n, dither).unwrap();
            assert!(distinct(&b) <= usize::from(n), "{n} {dither}: {}", distinct(&b));
            assert_eq!(b.dimensions(), a.dimensions());
        }
    }
}
