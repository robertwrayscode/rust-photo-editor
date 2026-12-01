//! Fun, phone-friendly effects: one-tap looks, sky replacement, portrait blur,
//! collages, stickers and text. Everything here is pure image maths (no GUI),
//! so it is shared by the desktop, web and iPhone builds and tested headless.

use crate::adjust::{self, luma, map_rgb};
use image::{GrayImage, Luma, Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use std::collections::VecDeque;
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Shader, Stroke, Transform,
};

// ===================================================================== looks

/// One-tap filter presets ("looks").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Original,
    Vivid,
    Pop,
    Warm,
    Cool,
    Vintage,
    Fade,
    Cinematic,
    Dramatic,
    Dreamy,
    Retro,
    Sepia,
    BlackWhite,
    Noir,
}

impl Look {
    pub const ALL: [Look; 14] = [
        Look::Original,
        Look::Vivid,
        Look::Pop,
        Look::Warm,
        Look::Cool,
        Look::Vintage,
        Look::Fade,
        Look::Cinematic,
        Look::Dramatic,
        Look::Dreamy,
        Look::Retro,
        Look::Sepia,
        Look::BlackWhite,
        Look::Noir,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Look::Original => "Original",
            Look::Vivid => "Vivid",
            Look::Pop => "Pop",
            Look::Warm => "Warm",
            Look::Cool => "Cool",
            Look::Vintage => "Vintage",
            Look::Fade => "Fade",
            Look::Cinematic => "Cinematic",
            Look::Dramatic => "Dramatic",
            Look::Dreamy => "Dreamy",
            Look::Retro => "Retro",
            Look::Sepia => "Sepia",
            Look::BlackWhite => "B&W",
            Look::Noir => "Noir",
        }
    }

    /// The look at full strength.
    pub fn apply(self, img: &RgbaImage) -> RgbaImage {
        let short = img.width().min(img.height()) as f32;
        match self {
            Look::Original => img.clone(),
            Look::Vivid => adjust::brightness_contrast(&adjust::vibrance(img, 45.0), 3.0, 12.0),
            Look::Pop => adjust::brightness_contrast(&adjust::hue_saturation(img, 0.0, 45.0, 0.0), 0.0, 20.0),
            Look::Warm => adjust::temperature_tint(&adjust::vibrance(img, 10.0), 35.0, 5.0),
            Look::Cool => adjust::temperature_tint(img, -35.0, -3.0),
            Look::Vintage => {
                let v = map_rgb(img, |[r, g, b]| {
                    let l = luma([r, g, b]);
                    let desat = |v: f32| l + (v - l) * 0.7;
                    let (r, g, b) = (desat(r), desat(g), desat(b));
                    [0.08 + r * 0.9 + 0.04, 0.07 + g * 0.85 + 0.02, 0.10 + b * 0.72]
                });
                adjust::add_noise(&adjust::vignette(&v, 35.0), 6.0, 7)
            }
            Look::Fade => map_rgb(img, |c| {
                let l = luma(c);
                c.map(|v| 0.1 + (l + (v - l) * 0.75) * 0.8)
            }),
            Look::Cinematic => {
                // Teal shadows, orange highlights, a little extra contrast.
                let v = map_rgb(img, |c| {
                    let l = luma(c);
                    let t = smoothstep(0.15, 0.85, l);
                    let shadow = [0.0, 0.42, 0.48];
                    let high = [1.0, 0.62, 0.32];
                    let mut o = [0.0; 3];
                    for i in 0..3 {
                        let tone = shadow[i] * (1.0 - t) + high[i] * t;
                        // soft-light style tint, 30% strength
                        let tinted = c[i] + (tone - 0.5) * 0.3 * (1.0 - (2.0 * c[i] - 1.0).abs());
                        o[i] = (tinted - 0.5) * 1.12 + 0.5;
                    }
                    o
                });
                adjust::vignette(&v, 20.0)
            }
            Look::Dramatic => {
                let v = adjust::brightness_contrast(&adjust::hue_saturation(img, 0.0, -25.0, 0.0), -4.0, 35.0);
                adjust::unsharp_mask(&adjust::vignette(&v, 45.0), (short / 800.0).clamp(1.0, 2.5), 0.6, 2)
            }
            Look::Dreamy => {
                let glow = soft_blur(img, (short / 60.0).max(2.0));
                let mut out = img.clone();
                out.par_chunks_mut(4).zip(glow.par_chunks(4)).for_each(|(p, g)| {
                    for c in 0..3 {
                        let a = p[c] as f32 / 255.0;
                        let b = g[c] as f32 / 255.0;
                        let screen = 1.0 - (1.0 - a) * (1.0 - b);
                        let v = a * 0.45 + screen * 0.55 + 0.03;
                        p[c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                });
                adjust::temperature_tint(&out, 8.0, 12.0)
            }
            Look::Retro => {
                // Cross-processed film: punchy reds, creamy highlights, green-tinted shadows.
                let v = map_rgb(img, |[r, g, b]| {
                    let s = |v: f32| v * v * (3.0 - 2.0 * v);
                    [s(r) * 0.95 + 0.05, g * 0.95 + 0.04, b * 0.7 + 0.12]
                });
                adjust::add_noise(&v, 8.0, 3)
            }
            Look::Sepia => adjust::vignette(&adjust::sepia(img), 25.0),
            Look::BlackWhite => adjust::brightness_contrast(&adjust::grayscale(img), 0.0, 10.0),
            Look::Noir => {
                let g = map_rgb(img, |c| {
                    let l = luma(c);
                    let v = smoothstep(0.05, 0.95, l);
                    [v, v, v]
                });
                adjust::add_noise(&adjust::vignette(&g, 55.0), 5.0, 11)
            }
        }
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Apply `look` with `strength` 0..=1 (0 = unchanged).
pub fn apply_look(img: &RgbaImage, look: Look, strength: f32) -> RgbaImage {
    let full = look.apply(img);
    if strength >= 0.999 {
        return full;
    }
    mix(img, &full, strength.clamp(0.0, 1.0))
}

/// `a + (b - a) * t` for every pixel (alpha kept from `a`).
fn mix(a: &RgbaImage, b: &RgbaImage, t: f32) -> RgbaImage {
    let mut out = a.clone();
    out.par_chunks_mut(4).zip(b.par_chunks(4)).for_each(|(p, q)| {
        for c in 0..3 {
            p[c] = (p[c] as f32 + (q[c] as f32 - p[c] as f32) * t).round() as u8;
        }
    });
    out
}

/// `a + (b - a) * mask` for every pixel, including alpha.
fn mix_masked(a: &RgbaImage, b: &RgbaImage, mask: &GrayImage) -> RgbaImage {
    let mut out = a.clone();
    out.par_chunks_mut(4).zip(b.par_chunks(4)).zip(mask.par_iter()).for_each(|((p, q), m)| {
        let t = *m as f32 / 255.0;
        for c in 0..4 {
            p[c] = (p[c] as f32 + (q[c] as f32 - p[c] as f32) * t).round() as u8;
        }
    });
    out
}

/// A wide blur done on a shrunken copy (fast even on phones, fine for glows).
pub fn soft_blur(img: &RgbaImage, sigma: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if sigma <= 3.0 {
        return adjust::gaussian_blur(img, sigma);
    }
    let k = 3.0 / sigma;
    let small = imageops::resize(img, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), imageops::FilterType::Triangle);
    imageops::resize(&imageops::blur(&small, 3.0), w, h, imageops::FilterType::Triangle)
}

/// Shrink so the longer side is at most `max` (returns the scale used).
fn shrink(img: &RgbaImage, max: u32) -> (RgbaImage, f32) {
    let (w, h) = img.dimensions();
    let k = (max as f32 / w.max(h) as f32).min(1.0);
    if k >= 1.0 {
        return (img.clone(), 1.0);
    }
    let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    (imageops::resize(img, nw, nh, imageops::FilterType::Triangle), k)
}

/// Blur a mask (any size) and scale it to `w` x `h`.
fn grow_mask(mask: &GrayImage, w: u32, h: u32, feather: f32) -> GrayImage {
    let soft = if feather > 0.05 { imageops::blur(mask, feather) } else { mask.clone() };
    if soft.dimensions() == (w, h) { soft } else { imageops::resize(&soft, w, h, imageops::FilterType::Triangle) }
}

// ===================================================================== sky

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyStyle {
    Blue,
    Sunset,
    Golden,
    Pink,
    Storm,
    Night,
}

impl SkyStyle {
    pub const ALL: [SkyStyle; 6] = [SkyStyle::Blue, SkyStyle::Sunset, SkyStyle::Golden, SkyStyle::Pink, SkyStyle::Storm, SkyStyle::Night];

    pub fn name(self) -> &'static str {
        match self {
            SkyStyle::Blue => "☀ Blue sky",
            SkyStyle::Sunset => "🌅 Sunset",
            SkyStyle::Golden => "✨ Golden hour",
            SkyStyle::Pink => "🌸 Cotton candy",
            SkyStyle::Storm => "⛈ Stormy",
            SkyStyle::Night => "🌙 Starry night",
        }
    }

    /// (top colour, horizon colour, cloud colour, cloud amount 0..=1)
    fn palette(self) -> ([f32; 3], [f32; 3], [f32; 3], f32) {
        match self {
            SkyStyle::Blue => ([0.12, 0.38, 0.85], [0.62, 0.82, 0.98], [1.0, 1.0, 1.0], 0.45),
            SkyStyle::Sunset => ([0.20, 0.18, 0.45], [1.0, 0.55, 0.25], [1.0, 0.70, 0.55], 0.40),
            SkyStyle::Golden => ([0.45, 0.60, 0.85], [1.0, 0.82, 0.50], [1.0, 0.93, 0.80], 0.35),
            SkyStyle::Pink => ([0.55, 0.60, 0.95], [1.0, 0.72, 0.82], [1.0, 0.92, 0.96], 0.50),
            SkyStyle::Storm => ([0.18, 0.20, 0.25], [0.52, 0.55, 0.60], [0.35, 0.37, 0.42], 0.85),
            SkyStyle::Night => ([0.01, 0.02, 0.08], [0.10, 0.14, 0.30], [0.20, 0.22, 0.32], 0.15),
        }
    }
}

/// Smooth value noise in 0..=1.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (xf, yf) = (x - xi, y - yi);
    let h = |dx: f32, dy: f32| {
        let ix = (xi + dx) as i32 as u32;
        let iy = (yi + dy) as i32 as u32;
        adjust::hash(ix.wrapping_mul(73_856_093) ^ iy.wrapping_mul(19_349_663), seed)
    };
    let (u, v) = (xf * xf * (3.0 - 2.0 * xf), yf * yf * (3.0 - 2.0 * yf));
    let a = h(0.0, 0.0) + (h(1.0, 0.0) - h(0.0, 0.0)) * u;
    let b = h(0.0, 1.0) + (h(1.0, 1.0) - h(0.0, 1.0)) * u;
    a + (b - a) * v
}

fn fbm(x: f32, y: f32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut f, mut norm) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..5 {
        sum += value_noise(x * f, y * f, seed + o) * amp;
        norm += amp;
        amp *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

/// Paint a sky `w` x `h` whose horizon colour is reached at row `horizon`.
pub fn make_sky(w: u32, h: u32, horizon: u32, style: SkyStyle, seed: u32) -> RgbaImage {
    // Skies are smooth: paint at most ~1000 px wide and scale up (much faster on phones).
    const MAX: u32 = 1000;
    if w.max(h) > MAX {
        let k = MAX as f32 / w.max(h) as f32;
        let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let small = make_sky(sw, sh, (horizon as f32 * k) as u32, style, seed);
        return imageops::resize(&small, w, h, imageops::FilterType::Triangle);
    }
    let (top, bottom, cloud, amount) = style.palette();
    let scale = 3.5 / w.max(1) as f32;
    let horizon = horizon.max(1) as f32;
    let mut out = RgbaImage::new(w, h);
    out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        let t = (y as f32 / horizon).clamp(0.0, 1.0).powf(0.8);
        let base: [f32; 3] = std::array::from_fn(|i| top[i] + (bottom[i] - top[i]) * t);
        for x in 0..w as usize {
            // Clouds: stretched sideways and thinner near the horizon.
            let n = fbm(x as f32 * scale, y as f32 * scale * 2.2, seed);
            let c = smoothstep(1.0 - amount, 1.0 - amount + 0.35, n) * (1.0 - t * 0.5);
            let shade = 0.85 + 0.15 * fbm(x as f32 * scale * 2.0 + 9.0, y as f32 * scale * 4.0, seed + 99);
            let mut px: [f32; 3] = std::array::from_fn(|i| base[i] + (cloud[i] * shade - base[i]) * c);
            if style == SkyStyle::Night {
                let star = adjust::hash((y * w as usize + x) as u32, seed + 5);
                if star > 0.9985 {
                    let b = (star - 0.9985) / 0.0015 * (1.0 - t);
                    px = px.map(|v| v + b);
                }
            }
            for i in 0..3 {
                row[x * 4 + i] = (px[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            row[x * 4 + 3] = 255;
        }
    });
    out
}

/// Find the sky: bright blue or overcast pixels, smooth, and connected to the top edge.
/// Returns `None` if there's barely any sky.
pub fn detect_sky(img: &RgbaImage) -> Option<GrayImage> {
    let (small, _) = shrink(img, 400);
    let (w, h) = small.dimensions();
    let px = |x: u32, y: u32| {
        let p = small.get_pixel(x, y);
        [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
    };
    let lum: Vec<f32> = small.pixels().map(|p| luma([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0])).collect();
    let sat_of = |[r, g, b]: [f32; 3]| {
        let max = r.max(g).max(b);
        if max > 0.0 { (max - r.min(g).min(b)) / max } else { 0.0 }
    };
    // What kind of sky is it? Judge from the top row, so that (say) a face
    // doesn't count as "sky" in a blue-sky photo.
    let top: [f32; 3] = {
        let mut acc = [0.0; 3];
        for x in 0..w {
            let p = px(x, 0);
            for i in 0..3 {
                acc[i] += p[i] / w as f32;
            }
        }
        acc
    };
    #[derive(PartialEq)]
    enum Kind {
        Blue,
        Grey,
        Warm,
    }
    let kind = if top[2] > top[0] + 0.03 {
        Kind::Blue
    } else if sat_of(top) < 0.15 {
        Kind::Grey
    } else {
        Kind::Warm
    };
    let skyish = |x: u32, y: u32| {
        let [r, g, b] = px(x, y);
        let l = lum[(y * w + x) as usize];
        let sat = sat_of([r, g, b]);
        let ok = match kind {
            // blue sky, or white clouds / haze in it
            Kind::Blue => (b >= r && b >= g * 0.9 && l > 0.28 && b > 0.4) || (l > 0.8 && sat < 0.12),
            Kind::Grey => l > 0.55 && sat < 0.2,
            Kind::Warm => l > 0.35 && sat < 0.85 && y < h * 2 / 3,
        };
        // Sky is smooth: low local contrast.
        let x0 = x.saturating_sub(1);
        let x1 = (x + 1).min(w - 1);
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        let gx = (lum[(y * w + x1) as usize] - lum[(y * w + x0) as usize]).abs();
        let gy = (lum[(y1 * w + x) as usize] - lum[(y0 * w + x) as usize]).abs();
        ok && gx + gy < 0.09
    };
    let mut mask = GrayImage::new(w, h);
    let mut queue = VecDeque::new();
    for x in 0..w {
        if skyish(x, 0) {
            mask.put_pixel(x, 0, Luma([255]));
            queue.push_back((x, 0u32));
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        let here = px(x, y);
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx >= w || ny >= h || mask.get_pixel(nx, ny)[0] != 0 {
                continue;
            }
            let there = px(nx, ny);
            let diff = (0..3).map(|i| (here[i] - there[i]).abs()).fold(0.0, f32::max);
            if diff < 0.08 && skyish(nx, ny) {
                mask.put_pixel(nx, ny, Luma([255]));
                queue.push_back((nx, ny));
            }
        }
    }
    let count = mask.pixels().filter(|p| p[0] > 0).count();
    if count < (w * h / 50) as usize {
        return None;
    }
    // Grow a touch into the skyline so no halo of old sky remains.
    let grown = imageops::blur(&mask, 1.2);
    let mut solid = GrayImage::new(w, h);
    for (d, s) in solid.pixels_mut().zip(grown.pixels()) {
        d[0] = if s[0] > 40 { 255 } else { 0 };
    }
    let (fw, fh) = img.dimensions();
    Some(grow_mask(&solid, fw, fh, 0.8))
}

/// Lowest row (0..h) that is mostly sky; where the new sky's horizon colour goes.
fn horizon_row(mask: &GrayImage) -> u32 {
    let (w, h) = mask.dimensions();
    let mut last = h / 2;
    for y in 0..h {
        let n = (0..w).filter(|&x| mask.get_pixel(x, y)[0] > 128).count();
        if n * 10 > w as usize {
            last = y;
        }
    }
    last.max(1)
}

/// Swap the sky. `mask` is 255 where the sky is. `blend` (0..=1) tints the
/// rest of the photo toward the new sky's light so it looks natural.
pub fn replace_sky(img: &RgbaImage, mask: &GrayImage, style: SkyStyle, blend: f32, seed: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let sky = make_sky(w, h, horizon_row(mask), style, seed);
    let (_, bottom, _, _) = style.palette();
    let k = blend.clamp(0.0, 1.0) * 0.35;
    let ground = map_rgb(img, |c| {
        let l = luma(c);
        std::array::from_fn(|i| {
            let lit = c[i] * (0.6 + 0.8 * bottom[i]);
            let night = if style == SkyStyle::Night { l * 0.55 * bottom[i] / 0.3 } else { lit };
            c[i] + (night - c[i]) * k
        })
    });
    mix_masked(&ground, &sky, mask)
}

// ===================================================================== portrait blur

/// Guess the main subject: colours common in the middle of the photo but rare
/// around the edges, favouring the centre. 255 = subject.
pub fn detect_subject(img: &RgbaImage) -> GrayImage {
    let (small, _) = shrink(img, 240);
    let (w, h) = small.dimensions();
    let bin = |p: &Rgba<u8>| ((p[0] as usize >> 4) << 8) | ((p[1] as usize >> 4) << 4) | (p[2] as usize >> 4);
    let mut fg = vec![1.0f32; 4096];
    let mut bg = vec![1.0f32; 4096];
    let (cx, cy) = (w as f32 / 2.0, h as f32 * 0.55);
    let (rx, ry) = (w as f32 * 0.28, h as f32 * 0.38);
    let border = (w.min(h) as f32 * 0.08).max(2.0);
    for (x, y, p) in small.enumerate_pixels() {
        let dx = (x as f32 - cx) / rx;
        let dy = (y as f32 - cy) / ry;
        if dx * dx + dy * dy < 1.0 {
            fg[bin(p)] += 1.0;
        }
        let (fx, fy) = (x as f32, y as f32);
        if fx < border || fy < border || fx > w as f32 - border || fy > h as f32 - border * 0.3 {
            bg[bin(p)] += 1.0;
        }
    }
    let (nf, nb) = (fg.iter().sum::<f32>(), bg.iter().sum::<f32>());
    let mut prob = GrayImage::new(w, h);
    for (x, y, p) in small.enumerate_pixels() {
        let b = bin(p);
        let ratio = (fg[b] / nf) / (bg[b] / nb);
        let dx = (x as f32 - cx) / (rx * 1.6);
        let dy = (y as f32 - cy) / (ry * 1.5);
        // Centre bias, but colours must still look "subject-like" to count.
        let prior = (0.4 * (-(dx * dx + dy * dy)).exp()).clamp(0.02, 0.98);
        let odds = ratio * prior / (1.0 - prior);
        prob.put_pixel(x, y, Luma([(odds / (1.0 + odds) * 255.0) as u8]));
    }
    let prob = imageops::blur(&prob, 1.5);
    // Keep the blob that touches the centre, then fill its holes.
    let mut keep = GrayImage::new(w, h);
    let seed = (cx as u32, (cy as u32).min(h - 1));
    let start = if prob.get_pixel(seed.0, seed.1)[0] >= 128 {
        Some(seed)
    } else {
        // nearest subject pixel to the centre
        prob.enumerate_pixels()
            .filter(|(_, _, p)| p[0] >= 128)
            .min_by_key(|(x, y, _)| (*x as i64 - seed.0 as i64).pow(2) + (*y as i64 - seed.1 as i64).pow(2))
            .map(|(x, y, _)| (x, y))
    };
    if let Some(s) = start {
        let mut q = VecDeque::from([s]);
        keep.put_pixel(s.0, s.1, Luma([255]));
        while let Some((x, y)) = q.pop_front() {
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < w && ny < h && keep.get_pixel(nx, ny)[0] == 0 && prob.get_pixel(nx, ny)[0] >= 128 {
                    keep.put_pixel(nx, ny, Luma([255]));
                    q.push_back((nx, ny));
                }
            }
        }
    } else {
        // Nothing stood out: fall back to a centred oval.
        for (x, y, p) in keep.enumerate_pixels_mut() {
            let dx = (x as f32 - cx) / rx;
            let dy = (y as f32 - cy) / ry;
            p[0] = if dx * dx + dy * dy < 1.0 { 255 } else { 0 };
        }
    }
    fill_holes(&mut keep);
    let (fw, fh) = img.dimensions();
    grow_mask(&keep, fw, fh, 1.5)
}

/// Anything not reachable from the border through background becomes subject.
fn fill_holes(m: &mut GrayImage) {
    let (w, h) = m.dimensions();
    let mut outside = vec![false; (w * h) as usize];
    let mut q = VecDeque::new();
    for x in 0..w {
        for y in [0, h - 1] {
            q.push_back((x, y));
        }
    }
    for y in 0..h {
        for x in [0, w - 1] {
            q.push_back((x, y));
        }
    }
    while let Some((x, y)) = q.pop_front() {
        let i = (y * w + x) as usize;
        if outside[i] || m.get_pixel(x, y)[0] != 0 {
            continue;
        }
        outside[i] = true;
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < w && ny < h {
                q.push_back((nx, ny));
            }
        }
    }
    for (i, p) in m.pixels_mut().enumerate() {
        if !outside[i] {
            p[0] = 255;
        }
    }
}

/// Blur everything except `subject` (255 = keep sharp). `amount` 0..=100.
pub fn portrait_blur(img: &RgbaImage, subject: &GrayImage, amount: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let sigma = amount.clamp(0.0, 100.0) / 100.0 * w.min(h) as f32 / 30.0;
    if sigma < 0.3 {
        return img.clone();
    }
    // Pull background colours into the subject area first, so the blur doesn't
    // smear a halo of the subject around its edges.
    let (small, k) = shrink(img, ((w.max(h) as f32) * (3.0 / sigma).min(1.0)).max(64.0) as u32);
    let small_mask = imageops::resize(subject, small.width(), small.height(), imageops::FilterType::Triangle);
    let mut bg_only = small.clone();
    let weights: GrayImage = GrayImage::from_fn(small.width(), small.height(), |x, y| Luma([255 - small_mask.get_pixel(x, y)[0]]));
    for (p, m) in bg_only.pixels_mut().zip(weights.pixels()) {
        let a = m[0] as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * a) / 255) as u8;
        }
        p[3] = 255;
    }
    let s = (sigma * k).max(0.5);
    let blurred = imageops::blur(&bg_only, s);
    let wblur = imageops::blur(&weights, s);
    let mut lens = RgbaImage::new(small.width(), small.height());
    for ((o, b), wt) in lens.pixels_mut().zip(blurred.pixels()).zip(wblur.pixels()) {
        let wv = (wt[0] as f32 / 255.0).max(1e-3);
        for c in 0..3 {
            o[c] = (b[c] as f32 / wv).round().clamp(0.0, 255.0) as u8;
        }
        o[3] = 255;
    }
    let lens = if lens.dimensions() == (w, h) { lens } else { imageops::resize(&lens, w, h, imageops::FilterType::Triangle) };
    // Background fully blurred, subject untouched, soft edge between.
    let mut out = mix_masked(img, &lens, &invert_mask(subject));
    for (o, i) in out.pixels_mut().zip(img.pixels()) {
        o[3] = i[3];
    }
    out
}

fn invert_mask(m: &GrayImage) -> GrayImage {
    let mut out = m.clone();
    for p in out.pixels_mut() {
        p[0] = 255 - p[0];
    }
    out
}

// ===================================================================== collage

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    SideBySide,
    Stacked,
    BigLeft,
    BigTop,
    Grid4,
    Grid6,
    Grid9,
    Strip,
}

impl Layout {
    pub const ALL: [Layout; 8] =
        [Layout::SideBySide, Layout::Stacked, Layout::BigLeft, Layout::BigTop, Layout::Grid4, Layout::Grid6, Layout::Grid9, Layout::Strip];

    pub fn name(self) -> &'static str {
        match self {
            Layout::SideBySide => "◫ 2 side by side",
            Layout::Stacked => "⊟ 2 stacked",
            Layout::BigLeft => "◧ 1 big + 2",
            Layout::BigTop => "⬒ 1 big + 3",
            Layout::Grid4 => "⊞ 4 grid",
            Layout::Grid6 => "▦ 6 grid",
            Layout::Grid9 => "▦ 9 grid",
            Layout::Strip => "🎞 Photo strip (4)",
        }
    }

    /// Cells as (x, y, w, h) fractions of the canvas.
    pub fn cells(self) -> Vec<(f32, f32, f32, f32)> {
        let grid = |cols: u32, rows: u32| {
            let mut v = Vec::new();
            for r in 0..rows {
                for c in 0..cols {
                    v.push((c as f32 / cols as f32, r as f32 / rows as f32, 1.0 / cols as f32, 1.0 / rows as f32));
                }
            }
            v
        };
        match self {
            Layout::SideBySide => grid(2, 1),
            Layout::Stacked => grid(1, 2),
            Layout::BigLeft => vec![(0.0, 0.0, 0.6, 1.0), (0.6, 0.0, 0.4, 0.5), (0.6, 0.5, 0.4, 0.5)],
            Layout::BigTop => {
                let mut v = vec![(0.0, 0.0, 1.0, 0.62)];
                for i in 0..3 {
                    v.push((i as f32 / 3.0, 0.62, 1.0 / 3.0, 0.38));
                }
                v
            }
            Layout::Grid4 => grid(2, 2),
            Layout::Grid6 => grid(2, 3),
            Layout::Grid9 => grid(3, 3),
            Layout::Strip => grid(1, 4),
        }
    }

    /// A sensible default canvas shape (width / height).
    pub fn default_aspect(self) -> f32 {
        match self {
            Layout::Strip => 0.35,
            Layout::Grid6 => 0.8,
            _ => 1.0,
        }
    }
}

/// Lay `photos` out in `layout` on a `w` x `h` canvas. `gap` is the spacing in
/// pixels, `radius` the corner rounding in pixels. Photos are cropped to fill
/// each cell; if there are fewer photos than cells they repeat.
pub fn collage(photos: &[RgbaImage], layout: Layout, w: u32, h: u32, gap: f32, radius: f32, background: Rgba<u8>) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, background);
    if photos.is_empty() {
        return out;
    }
    let cells = layout.cells();
    let tiles: Vec<(u32, u32, RgbaImage)> = cells
        .par_iter()
        .enumerate()
        .filter_map(|(i, &(fx, fy, fw, fh))| {
            // Outer gap is a full gap; inner gaps are shared by neighbours.
            let x0 = fx * w as f32 + if fx <= 0.0 { gap } else { gap / 2.0 };
            let y0 = fy * h as f32 + if fy <= 0.0 { gap } else { gap / 2.0 };
            let x1 = (fx + fw) * w as f32 - if fx + fw >= 0.999 { gap } else { gap / 2.0 };
            let y1 = (fy + fh) * h as f32 - if fy + fh >= 0.999 { gap } else { gap / 2.0 };
            let (cw, ch) = ((x1 - x0).round() as i64, (y1 - y0).round() as i64);
            if cw < 1 || ch < 1 {
                return None;
            }
            let tile = cover(&photos[i % photos.len()], cw as u32, ch as u32);
            Some((x0.round() as u32, y0.round() as u32, rounded(tile, radius)))
        })
        .collect();
    for (x, y, t) in tiles {
        for (tx, ty, p) in t.enumerate_pixels() {
            let (ox, oy) = (x + tx, y + ty);
            if ox < w && oy < h {
                crate::tools::paint_over(out.get_pixel_mut(ox, oy), Rgba([p[0], p[1], p[2], 255]), p[3] as f32 / 255.0, false);
            }
        }
    }
    out
}

/// Scale and centre-crop `img` to exactly fill `w` x `h`.
pub fn cover(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (iw, ih) = img.dimensions();
    let k = (w as f32 / iw as f32).max(h as f32 / ih as f32);
    let (nw, nh) = (((iw as f32 * k).ceil() as u32).max(w), ((ih as f32 * k).ceil() as u32).max(h));
    let scaled = imageops::resize(img, nw, nh, imageops::FilterType::Triangle);
    imageops::crop_imm(&scaled, (nw - w) / 2, (nh - h) / 2, w, h).to_image()
}

/// Round the corners of `img` (anti-aliased).
fn rounded(mut img: RgbaImage, radius: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let r = radius.min(w as f32 / 2.0).min(h as f32 / 2.0);
    if r < 0.5 {
        return img;
    }
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = fx.clamp(r, w as f32 - r);
        let cy = fy.clamp(r, h as f32 - r);
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let a = (r - d + 0.5).clamp(0.0, 1.0);
        p[3] = (p[3] as f32 * a).round() as u8;
    }
    img
}

// ===================================================================== tiny-skia helpers

fn to_pixmap(img: &RgbaImage) -> Option<Pixmap> {
    let mut pm = Pixmap::new(img.width(), img.height())?;
    for (d, s) in pm.pixels_mut().iter_mut().zip(img.pixels()) {
        *d = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
    }
    Some(pm)
}

fn from_pixmap(pm: &Pixmap) -> RgbaImage {
    let mut img = RgbaImage::new(pm.width(), pm.height());
    for (d, s) in img.pixels_mut().zip(pm.pixels()) {
        let c = s.demultiply();
        *d = Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

fn paint(c: Rgba<u8>) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(tiny_skia::Color::from_rgba8(c[0], c[1], c[2], c[3])), anti_alias: true, ..Default::default() }
}

fn round_stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

fn rgb(r: u8, g: u8, b: u8) -> Rgba<u8> {
    Rgba([r, g, b, 255])
}

fn rrect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w / 2.0).min(h / 2.0);
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
}

fn ellipse(pb: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32) {
    if let Some(r) = tiny_skia::Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0) {
        pb.push_oval(r);
    }
}

fn polygon(pb: &mut PathBuilder, pts: &[(f32, f32)]) {
    for (i, &(x, y)) in pts.iter().enumerate() {
        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
    }
    pb.close();
}

fn build(f: impl FnOnce(&mut PathBuilder)) -> Option<Path> {
    let mut pb = PathBuilder::new();
    f(&mut pb);
    pb.finish()
}

/// Add a soft drop shadow and some padding around an image with transparency.
fn with_shadow(img: &RgbaImage) -> RgbaImage {
    let pad = (img.width().min(img.height()) / 14).clamp(8, 48);
    let (w, h) = (img.width() + pad * 2, img.height() + pad * 2);
    let mut alpha = GrayImage::new(w, h);
    let off = pad / 3;
    for (x, y, p) in img.enumerate_pixels() {
        alpha.put_pixel(x + pad + off / 2, y + pad + off, Luma([p[3]]));
    }
    let alpha = imageops::blur(&alpha, pad as f32 / 3.0);
    let mut out = RgbaImage::from_fn(w, h, |x, y| Rgba([0, 0, 0, (alpha.get_pixel(x, y)[0] as f32 * 0.35) as u8]));
    for (x, y, p) in img.enumerate_pixels() {
        crate::tools::paint_over(out.get_pixel_mut(x + pad, y + pad), Rgba([p[0], p[1], p[2], 255]), p[3] as f32 / 255.0, false);
    }
    out
}

// ===================================================================== text

/// The fonts that ship with the app (the same ones the interface uses).
fn fonts() -> (ab_glyph::FontRef<'static>, ab_glyph::FontRef<'static>) {
    let text = ab_glyph::FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).expect("built-in font");
    let emoji = ab_glyph::FontRef::try_from_slice(epaint_default_fonts::NOTO_EMOJI_REGULAR).expect("built-in emoji font");
    (text, emoji)
}

/// Turn `text` (may have several lines, may include emoji) into one path,
/// lines centred. Returns the path and its size.
fn text_path(text: &str, size: f32) -> Option<(Path, f32, f32)> {
    use ab_glyph::{Font, OutlineCurve, ScaleFont};
    let (main, emoji) = fonts();
    let sm = main.as_scaled(size);
    let line_h = sm.ascent() - sm.descent() + sm.line_gap();
    let pick = |c: char| -> (&ab_glyph::FontRef<'static>, ab_glyph::GlyphId) {
        let g = main.glyph_id(c);
        if g.0 == 0 {
            let e = emoji.glyph_id(c);
            if e.0 != 0 {
                return (&emoji, e);
            }
        }
        (&main, g)
    };
    let lines: Vec<&str> = text.lines().collect();
    let widths: Vec<f32> = lines
        .iter()
        .map(|l| {
            let mut wsum = 0.0;
            let mut prev: Option<ab_glyph::GlyphId> = None;
            for c in l.chars().filter(|c| !c.is_control() && *c != '\u{fe0f}') {
                let (f, g) = pick(c);
                let s = f.as_scaled(size);
                if let Some(p) = prev {
                    wsum += sm.kern(p, g);
                }
                wsum += s.h_advance(g);
                prev = Some(g);
            }
            wsum
        })
        .collect();
    let width = widths.iter().cloned().fold(0.0, f32::max);
    if width <= 0.0 {
        return None;
    }
    let mut pb = PathBuilder::new();
    for (li, line) in lines.iter().enumerate() {
        let mut pen = (width - widths[li]) / 2.0;
        let baseline = li as f32 * line_h + sm.ascent();
        let mut prev: Option<ab_glyph::GlyphId> = None;
        for c in line.chars().filter(|c| !c.is_control() && *c != '\u{fe0f}') {
            let (f, g) = pick(c);
            let s = f.as_scaled(size);
            if let Some(p) = prev {
                pen += sm.kern(p, g);
            }
            if let Some(outline) = f.outline(g) {
                let sf = s.scale_factor();
                let map = |p: ab_glyph::Point| (pen + p.x * sf.horizontal, baseline - p.y * sf.vertical);
                let mut last: Option<(f32, f32)> = None;
                for curve in &outline.curves {
                    let (start, end) = match curve {
                        OutlineCurve::Line(a, b) => (map(*a), map(*b)),
                        OutlineCurve::Quad(a, _, b) => (map(*a), map(*b)),
                        OutlineCurve::Cubic(a, _, _, b) => (map(*a), map(*b)),
                    };
                    let connected = last.is_some_and(|l| (l.0 - start.0).abs() < 0.01 && (l.1 - start.1).abs() < 0.01);
                    if !connected {
                        if last.is_some() {
                            pb.close();
                        }
                        pb.move_to(start.0, start.1);
                    }
                    match curve {
                        OutlineCurve::Line(_, _) => pb.line_to(end.0, end.1),
                        OutlineCurve::Quad(_, c1, _) => {
                            let c = map(*c1);
                            pb.quad_to(c.0, c.1, end.0, end.1)
                        }
                        OutlineCurve::Cubic(_, c1, c2, _) => {
                            let (c1, c2) = (map(*c1), map(*c2));
                            pb.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1)
                        }
                    }
                    last = Some(end);
                }
                if last.is_some() {
                    pb.close();
                }
            }
            pen += s.h_advance(g);
            prev = Some(g);
        }
    }
    let height = lines.len() as f32 * line_h - sm.line_gap();
    pb.finish().map(|p| (p, width, height))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub color: Rgba<u8>,
    /// Outline colour, drawn around the letters (the classic meme look).
    pub outline: Option<Rgba<u8>>,
    /// Coloured label behind the text.
    pub background: Option<Rgba<u8>>,
    pub bold: bool,
    pub shadow: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self { color: rgb(255, 255, 255), outline: Some(rgb(0, 0, 0)), background: None, bold: true, shadow: false }
    }
}

/// Render text into a tight transparent image (letters ~`size` px tall).
pub fn render_text(text: &str, size: f32, style: &TextStyle) -> Option<RgbaImage> {
    let (path, tw, th) = text_path(text, size)?;
    let bold = if style.bold { size * 0.06 } else { 0.0 };
    let outline = if style.outline.is_some() { size * 0.09 } else { 0.0 };
    let pad = (bold / 2.0 + outline + size * if style.background.is_some() { 0.3 } else { 0.05 }).ceil();
    let (w, h) = ((tw + pad * 2.0).ceil() as u32, (th + pad * 2.0).ceil() as u32);
    let mut pm = Pixmap::new(w.max(1), h.max(1))?;
    let t = Transform::from_translate(pad, pad);
    if let Some(bg) = style.background {
        let r = size * 0.35;
        if let Some(p) = build(|pb| rrect(pb, 0.0, 0.0, w as f32, h as f32, r)) {
            pm.fill_path(&p, &paint(bg), FillRule::Winding, Transform::identity(), None);
        }
    }
    if let Some(oc) = style.outline {
        pm.stroke_path(&path, &paint(oc), &round_stroke(outline * 2.0 + bold), t, None);
    }
    if bold > 0.0 {
        pm.stroke_path(&path, &paint(style.color), &round_stroke(bold), t, None);
    }
    pm.fill_path(&path, &paint(style.color), FillRule::Winding, t, None);
    let img = from_pixmap(&pm);
    Some(if style.shadow { with_shadow(&img) } else { img })
}

// ===================================================================== stickers

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sticker {
    Heart,
    Star,
    Sparkles,
    Sun,
    Crown,
    Sunglasses,
    Wow,
    Lightning,
    Rainbow,
    PartyHat,
    Mustache,
    Emoji(char),
}

/// Emoji that can be used as stickers (drawn in the chosen colour).
pub const EMOJI_STICKERS: &[char] =
    &['😂', '😍', '😎', '😜', '🥳', '😱', '🔥', '👍', '🎉', '💯', '🐶', '🐱', '🌸', '🍕', '⚽', '🎂', '🦄', '👑', '💋', '🚀'];

impl Sticker {
    pub const DRAWN: [Sticker; 11] = [
        Sticker::Heart,
        Sticker::Star,
        Sticker::Sparkles,
        Sticker::Sun,
        Sticker::Crown,
        Sticker::Sunglasses,
        Sticker::Wow,
        Sticker::Lightning,
        Sticker::Rainbow,
        Sticker::PartyHat,
        Sticker::Mustache,
    ];

    pub fn name(self) -> String {
        match self {
            Sticker::Heart => "Heart".into(),
            Sticker::Star => "Star".into(),
            Sticker::Sparkles => "Sparkles".into(),
            Sticker::Sun => "Sunshine".into(),
            Sticker::Crown => "Crown".into(),
            Sticker::Sunglasses => "Sunglasses".into(),
            Sticker::Wow => "WOW!".into(),
            Sticker::Lightning => "Lightning".into(),
            Sticker::Rainbow => "Rainbow".into(),
            Sticker::PartyHat => "Party hat".into(),
            Sticker::Mustache => "Mustache".into(),
            Sticker::Emoji(c) => c.to_string(),
        }
    }

    /// Draw the sticker with a white die-cut border and a soft shadow.
    /// `tint` colours emoji stickers.
    pub fn render(self, tint: Rgba<u8>) -> RgbaImage {
        self.render_sized(tint, 512, true)
    }

    /// Draw the sticker about `size` pixels across (small sizes for thumbnails).
    pub fn render_sized(self, tint: Rgba<u8>, size: u32, shadow: bool) -> RgbaImage {
        let k = size.max(8) as f32 / 512.0;
        if let Sticker::Emoji(c) = self {
            let style = TextStyle { color: tint, outline: Some(rgb(255, 255, 255)), background: None, bold: false, shadow };
            return render_text(&c.to_string(), 360.0 * k, &style).unwrap_or_else(|| RgbaImage::new(1, 1));
        }
        let shapes = self.shapes();
        let mut pm = Pixmap::new(size.max(8), size.max(8)).expect("sticker pixmap");
        let t = Transform::from_scale(k, k);
        // Die-cut white border behind everything.
        for (p, fill, _) in &shapes {
            let width = match fill {
                Fill::Solid(_) => 34.0,
                Fill::Line(_, w) | Fill::Band(_, w) => 34.0 + w,
            };
            pm.stroke_path(p, &paint(rgb(255, 255, 255)), &round_stroke(width), t, None);
            if let Fill::Solid(_) = fill {
                pm.fill_path(p, &paint(rgb(255, 255, 255)), FillRule::Winding, t, None);
            }
        }
        for (p, fill, stroke) in &shapes {
            match fill {
                Fill::Solid(c) => pm.fill_path(p, &paint(*c), FillRule::Winding, t, None),
                Fill::Line(c, w) => pm.stroke_path(p, &paint(*c), &round_stroke(*w), t, None),
                Fill::Band(c, w) => {
                    let s = Stroke { width: *w, line_cap: LineCap::Butt, ..Default::default() };
                    pm.stroke_path(p, &paint(*c), &s, t, None)
                }
            }
            if let Some((c, w)) = stroke {
                pm.stroke_path(p, &paint(*c), &round_stroke(*w), t, None);
            }
        }
        if self == Sticker::Wow {
            let style = TextStyle { color: rgb(235, 30, 70), outline: None, background: None, bold: true, shadow: false };
            if let Some(txt) = render_text("WOW!", 120.0 * k, &style) {
                let mut img = from_pixmap(&pm);
                let (x, y) = ((256.0 * k) as i64 - txt.width() as i64 / 2, (225.0 * k) as i64 - txt.height() as i64 / 2);
                imageops::overlay(&mut img, &txt, x, y);
                return if shadow { with_shadow(&img) } else { img };
            }
        }
        let img = from_pixmap(&pm);
        if shadow { with_shadow(&img) } else { img }
    }

    fn shapes(self) -> Vec<(Path, Fill, Outline)> {
        let mut v: Vec<(Option<Path>, Fill, Outline)> = Vec::new();
        let dark = rgb(40, 30, 30);
        match self {
            Sticker::Heart => {
                v.push((
                    build(|pb| {
                        pb.move_to(256.0, 450.0);
                        pb.cubic_to(100.0, 340.0, 40.0, 250.0, 40.0, 175.0);
                        pb.cubic_to(40.0, 105.0, 95.0, 62.0, 152.0, 62.0);
                        pb.cubic_to(200.0, 62.0, 236.0, 92.0, 256.0, 132.0);
                        pb.cubic_to(276.0, 92.0, 312.0, 62.0, 360.0, 62.0);
                        pb.cubic_to(417.0, 62.0, 472.0, 105.0, 472.0, 175.0);
                        pb.cubic_to(472.0, 250.0, 412.0, 340.0, 256.0, 450.0);
                        pb.close();
                    }),
                    Fill::Solid(rgb(238, 40, 75)),
                    Some((rgb(190, 20, 55), 8.0)),
                ));
                v.push((build(|pb| ellipse(pb, 145.0, 150.0, 34.0, 22.0)), Fill::Solid(Rgba([255, 255, 255, 170])), None));
            }
            Sticker::Star => {
                let pts: Vec<(f32, f32)> = (0..10)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                        let r = if i % 2 == 0 { 230.0 } else { 100.0 };
                        (256.0 + r * a.cos(), 275.0 + r * a.sin())
                    })
                    .collect();
                v.push((build(|pb| polygon(pb, &pts)), Fill::Solid(rgb(255, 205, 40)), Some((rgb(235, 140, 0), 12.0))));
            }
            Sticker::Sparkles => {
                for (cx, cy, r, col) in
                    [(215.0, 290.0, 190.0, rgb(255, 215, 60)), (400.0, 120.0, 95.0, rgb(255, 240, 140)), (410.0, 410.0, 65.0, rgb(255, 190, 60))]
                {
                    let k = 0.14 * r;
                    v.push((
                        build(|pb| {
                            pb.move_to(cx, cy - r);
                            pb.quad_to(cx + k, cy - k, cx + r, cy);
                            pb.quad_to(cx + k, cy + k, cx, cy + r);
                            pb.quad_to(cx - k, cy + k, cx - r, cy);
                            pb.quad_to(cx - k, cy - k, cx, cy - r);
                            pb.close();
                        }),
                        Fill::Solid(col),
                        Some((rgb(240, 160, 20), 6.0)),
                    ));
                }
            }
            Sticker::Sun => {
                for i in 0..12 {
                    let a = i as f32 * std::f32::consts::TAU / 12.0;
                    let s = 0.17;
                    let p = |r: f32, da: f32| (256.0 + r * (a + da).cos(), 256.0 + r * (a + da).sin());
                    v.push((build(|pb| polygon(pb, &[p(150.0, -s), p(240.0, 0.0), p(150.0, s)])), Fill::Solid(rgb(255, 160, 30)), None));
                }
                v.push((build(|pb| ellipse(pb, 256.0, 256.0, 150.0, 150.0)), Fill::Solid(rgb(255, 215, 50)), Some((rgb(255, 160, 30), 10.0))));
                v.push((build(|pb| ellipse(pb, 210.0, 235.0, 16.0, 22.0)), Fill::Solid(dark), None));
                v.push((build(|pb| ellipse(pb, 302.0, 235.0, 16.0, 22.0)), Fill::Solid(dark), None));
                v.push((
                    build(|pb| {
                        pb.move_to(195.0, 295.0);
                        pb.quad_to(256.0, 350.0, 317.0, 295.0);
                    }),
                    Fill::Line(dark, 14.0),
                    None,
                ));
                v.push((build(|pb| ellipse(pb, 175.0, 290.0, 22.0, 14.0)), Fill::Solid(Rgba([255, 120, 120, 150])), None));
                v.push((build(|pb| ellipse(pb, 337.0, 290.0, 22.0, 14.0)), Fill::Solid(Rgba([255, 120, 120, 150])), None));
            }
            Sticker::Crown => {
                let gold = rgb(255, 196, 40);
                v.push((
                    build(|pb| polygon(pb, &[(60.0, 410.0), (55.0, 165.0), (160.0, 285.0), (256.0, 105.0), (352.0, 285.0), (457.0, 165.0), (452.0, 410.0)])),
                    Fill::Solid(gold),
                    Some((rgb(215, 140, 0), 10.0)),
                ));
                v.push((build(|pb| rrect(pb, 60.0, 360.0, 392.0, 55.0, 8.0)), Fill::Solid(rgb(240, 165, 20)), Some((rgb(215, 140, 0), 8.0))));
                for (x, y, r, c) in [
                    (55.0, 160.0, 26.0, rgb(230, 40, 70)),
                    (256.0, 100.0, 30.0, rgb(40, 120, 240)),
                    (457.0, 160.0, 26.0, rgb(230, 40, 70)),
                    (150.0, 388.0, 17.0, rgb(230, 40, 70)),
                    (256.0, 388.0, 19.0, rgb(40, 190, 120)),
                    (362.0, 388.0, 17.0, rgb(40, 120, 240)),
                ] {
                    v.push((build(|pb| ellipse(pb, x, y, r, r)), Fill::Solid(c), Some((rgb(255, 255, 255), 5.0))));
                }
            }
            Sticker::Sunglasses => {
                let black = rgb(20, 20, 28);
                v.push((build(|pb| rrect(pb, 25.0, 185.0, 462.0, 34.0, 14.0)), Fill::Solid(black), None));
                v.push((build(|pb| rrect(pb, 40.0, 195.0, 195.0, 140.0, 55.0)), Fill::Solid(black), None));
                v.push((build(|pb| rrect(pb, 277.0, 195.0, 195.0, 140.0, 55.0)), Fill::Solid(black), None));
                for x in [80.0, 317.0] {
                    v.push((
                        build(|pb| {
                            pb.move_to(x, 230.0);
                            pb.line_to(x + 45.0, 230.0);
                        }),
                        Fill::Line(Rgba([255, 255, 255, 200]), 14.0),
                        None,
                    ));
                    v.push((
                        build(|pb| {
                            pb.move_to(x + 70.0, 230.0);
                            pb.line_to(x + 85.0, 230.0);
                        }),
                        Fill::Line(Rgba([255, 255, 255, 200]), 14.0),
                        None,
                    ));
                }
            }
            Sticker::Wow => {
                v.push((
                    build(|pb| {
                        ellipse(pb, 256.0, 225.0, 225.0, 165.0);
                        polygon(pb, &[(150.0, 340.0), (95.0, 480.0), (250.0, 380.0)]);
                    }),
                    Fill::Solid(rgb(255, 255, 255)),
                    Some((dark, 12.0)),
                ));
                // Cover the inner halves of the outline where the tail meets the bubble.
                v.push((
                    build(|pb| {
                        ellipse(pb, 256.0, 225.0, 219.0, 159.0);
                        polygon(pb, &[(160.0, 340.0), (110.0, 462.0), (245.0, 372.0), (240.0, 340.0)]);
                    }),
                    Fill::Solid(rgb(255, 255, 255)),
                    None,
                ));
            }
            Sticker::Lightning => {
                v.push((
                    build(|pb| polygon(pb, &[(310.0, 20.0), (105.0, 290.0), (235.0, 290.0), (180.0, 492.0), (410.0, 205.0), (275.0, 205.0), (345.0, 20.0)])),
                    Fill::Solid(rgb(255, 222, 0)),
                    Some((rgb(240, 150, 0), 12.0)),
                ));
            }
            Sticker::Rainbow => {
                let colors =
                    [rgb(235, 50, 60), rgb(255, 150, 30), rgb(255, 220, 40), rgb(60, 190, 90), rgb(40, 130, 235), rgb(140, 70, 200)];
                for (i, c) in colors.iter().enumerate() {
                    let r = 195.0 - i as f32 * 26.0;
                    v.push((
                        build(|pb| {
                            for k in 0..=48 {
                                let a = std::f32::consts::PI + k as f32 / 48.0 * std::f32::consts::PI;
                                let (x, y) = (256.0 + r * a.cos(), 400.0 + r * a.sin());
                                if k == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
                            }
                        }),
                        Fill::Band(*c, 29.0),
                        None,
                    ));
                }
                for (x, y, r) in [(62.0, 408.0, 38.0), (104.0, 428.0, 32.0), (52.0, 440.0, 26.0), (450.0, 408.0, 38.0), (408.0, 428.0, 32.0), (460.0, 440.0, 26.0)] {
                    v.push((build(|pb| ellipse(pb, x, y, r, r)), Fill::Solid(rgb(250, 250, 255)), Some((rgb(200, 210, 230), 5.0))));
                }
            }
            Sticker::PartyHat => {
                v.push((build(|pb| polygon(pb, &[(256.0, 50.0), (120.0, 440.0), (392.0, 440.0)])), Fill::Solid(rgb(80, 130, 250)), Some((rgb(40, 80, 200), 8.0))));
                for (x, y, r, c) in [
                    (240.0, 190.0, 18.0, rgb(255, 220, 50)),
                    (285.0, 270.0, 22.0, rgb(255, 90, 160)),
                    (205.0, 330.0, 22.0, rgb(80, 230, 160)),
                    (300.0, 380.0, 20.0, rgb(255, 220, 50)),
                    (170.0, 410.0, 14.0, rgb(255, 90, 160)),
                ] {
                    v.push((build(|pb| ellipse(pb, x, y, r, r)), Fill::Solid(c), None));
                }
                v.push((build(|pb| rrect(pb, 105.0, 420.0, 302.0, 44.0, 22.0)), Fill::Solid(rgb(255, 200, 40)), Some((rgb(230, 150, 0), 6.0))));
                v.push((build(|pb| ellipse(pb, 256.0, 48.0, 40.0, 40.0)), Fill::Solid(rgb(255, 90, 160)), Some((rgb(220, 40, 120), 6.0))));
            }
            Sticker::Mustache => {
                v.push((
                    build(|pb| {
                        pb.move_to(256.0, 220.0);
                        pb.cubic_to(220.0, 160.0, 130.0, 165.0, 92.0, 230.0);
                        pb.cubic_to(72.0, 262.0, 40.0, 262.0, 18.0, 236.0);
                        pb.cubic_to(38.0, 335.0, 185.0, 345.0, 256.0, 270.0);
                        pb.cubic_to(327.0, 345.0, 474.0, 335.0, 494.0, 236.0);
                        pb.cubic_to(472.0, 262.0, 440.0, 262.0, 420.0, 230.0);
                        pb.cubic_to(382.0, 165.0, 292.0, 160.0, 256.0, 220.0);
                        pb.close();
                    }),
                    Fill::Solid(rgb(70, 42, 25)),
                    Some((rgb(40, 22, 12), 6.0)),
                ));
            }
            Sticker::Emoji(_) => {}
        }
        v.into_iter().filter_map(|(p, f, s)| p.map(|p| (p, f, s))).collect()
    }
}

/// Optional outline (colour, width) drawn on top of a shape.
type Outline = Option<(Rgba<u8>, f32)>;

enum Fill {
    Solid(Rgba<u8>),
    /// Stroked line with round ends.
    Line(Rgba<u8>, f32),
    /// Stroked band with square ends (rainbow stripes).
    Band(Rgba<u8>, f32),
}

// ===================================================================== placing

/// Draw `overlay` onto a transparent `w` x `h` layer, centred at `center`,
/// scaled by `scale` and rotated by `angle` radians.
pub fn place(w: u32, h: u32, overlay: &RgbaImage, center: (f32, f32), scale: f32, angle: f32) -> RgbaImage {
    let (Some(mut dst), Some(src)) = (Pixmap::new(w.max(1), h.max(1)), to_pixmap(overlay)) else {
        return RgbaImage::new(w.max(1), h.max(1));
    };
    let t = Transform::from_translate(center.0, center.1)
        .pre_rotate(angle.to_degrees())
        .pre_scale(scale, scale)
        .pre_translate(-(overlay.width() as f32) / 2.0, -(overlay.height() as f32) / 2.0);
    let pp = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
    dst.draw_pixmap(0, 0, src.as_ref(), &pp, t, None);
    from_pixmap(&dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(w: u32, h: u32) -> RgbaImage {
        // Blue sky on top, green-brown ground below, a red "person" in the middle.
        RgbaImage::from_fn(w, h, |x, y| {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            if (fx - 0.5).abs() < 0.12 && fy > 0.3 && fy < 0.9 {
                Rgba([200, 40, 40, 255])
            } else if fy < 0.45 {
                Rgba([90, 150, 235, 255])
            } else {
                Rgba([70, 110, 40, 255])
            }
        })
    }

    #[test]
    fn looks_keep_size_and_original_is_identity() {
        let img = photo(40, 30);
        for l in Look::ALL {
            let out = apply_look(&img, l, 1.0);
            assert_eq!(out.dimensions(), img.dimensions(), "{}", l.name());
        }
        assert_eq!(apply_look(&img, Look::Original, 1.0), img);
        assert_eq!(apply_look(&img, Look::Noir, 0.0), img);
    }

    #[test]
    fn sky_is_found_and_replaced() {
        let img = photo(120, 80);
        let mask = detect_sky(&img).expect("sky found");
        assert!(mask.get_pixel(10, 5)[0] > 200, "top-left is sky");
        assert!(mask.get_pixel(10, 70)[0] < 50, "ground is not sky");
        assert!(mask.get_pixel(60, 50)[0] < 50, "subject is not sky");
        let out = replace_sky(&img, &mask, SkyStyle::Sunset, 0.5, 1);
        assert_ne!(out.get_pixel(10, 5), img.get_pixel(10, 5));
        // No sky at all: a plain dark image.
        assert!(detect_sky(&RgbaImage::from_pixel(50, 50, Rgba([20, 20, 20, 255]))).is_none());
    }

    #[test]
    fn subject_stays_sharp_background_blurs() {
        let mut img = photo(120, 80);
        // Add fine detail everywhere so blurring is measurable.
        for (x, y, p) in img.enumerate_pixels_mut() {
            if (x + y) % 2 == 0 {
                p[1] = p[1].saturating_add(40);
            }
        }
        let subject = detect_subject(&img);
        assert!(subject.get_pixel(60, 50)[0] > 200, "centre is subject");
        assert!(subject.get_pixel(3, 75)[0] < 60, "corner is background");
        let out = portrait_blur(&img, &subject, 80.0);
        assert_eq!(out.get_pixel(60, 50), img.get_pixel(60, 50));
        let detail = |im: &RgbaImage| (im.get_pixel(5, 70)[1] as i32 - im.get_pixel(6, 70)[1] as i32).abs();
        assert!(detail(&out) < detail(&img), "background detail is softened");
    }

    #[test]
    fn collage_fills_cells() {
        let red = RgbaImage::from_pixel(30, 20, Rgba([255, 0, 0, 255]));
        let blue = RgbaImage::from_pixel(20, 30, Rgba([0, 0, 255, 255]));
        let out = collage(&[red, blue], Layout::SideBySide, 200, 100, 10.0, 0.0, Rgba([255, 255, 255, 255]));
        assert_eq!(out.dimensions(), (200, 100));
        assert_eq!(*out.get_pixel(50, 50), Rgba([255, 0, 0, 255]));
        assert_eq!(*out.get_pixel(150, 50), Rgba([0, 0, 255, 255]));
        assert_eq!(*out.get_pixel(2, 2), Rgba([255, 255, 255, 255]), "gap shows background");
        assert_eq!(*out.get_pixel(100, 50), Rgba([255, 255, 255, 255]), "gap between photos");
        for l in Layout::ALL {
            let n = l.cells().len();
            assert!(n >= 2);
            let out = collage(&[photo(10, 10)], l, 90, 90, 4.0, 6.0, Rgba([0, 0, 0, 255]));
            assert_eq!(out.dimensions(), (90, 90));
        }
    }

    #[test]
    fn text_and_stickers_render() {
        let t = render_text("Hi there\n😎", 48.0, &TextStyle::default()).expect("text");
        assert!(t.width() > 100 && t.height() > 80);
        assert!(t.pixels().any(|p| p[3] == 255 && p[0] == 255), "white letters");
        assert!(t.pixels().any(|p| p[3] == 255 && p[0] == 0), "black outline");
        for s in Sticker::DRAWN.into_iter().chain([Sticker::Emoji('🔥')]) {
            let img = s.render(rgb(255, 100, 0));
            assert!(img.pixels().filter(|p| p[3] > 200).count() > 1000, "{} is drawn", s.name());
        }
        assert!(render_text("", 40.0, &TextStyle::default()).is_none());
    }

    #[test]
    fn place_centres_and_scales() {
        let dot = RgbaImage::from_pixel(10, 10, Rgba([255, 0, 0, 255]));
        let layer = place(100, 100, &dot, (50.0, 50.0), 2.0, 0.0);
        assert_eq!(layer.get_pixel(50, 50)[3], 255);
        assert_eq!(layer.get_pixel(42, 50)[3], 255, "scaled to 20px wide");
        assert_eq!(layer.get_pixel(20, 20)[3], 0);
    }
}
