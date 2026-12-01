//! "Magic" features you rarely find in other photo editors. Pure image maths (no GUI),
//! shared by the desktop, web and iPhone builds and tested headless:
//!
//! * **Time machine** – make a photo look like it came from the 1920s … 1990s.
//! * **Colour match** – copy the colours and mood of any photo onto another.
//! * **Smart crop** – find the best framing for Instagram, stories and prints.
//! * **Recipe codes** – turn your colour edits into a short code a friend can paste.
//! * **Hidden messages** – tuck secret text inside the pixels of a PNG.
//! * **Living photos** – make part of a still move (clouds, water) as a looping GIF.

use crate::adjust::{self, luma, map_rgb};
use crate::document::Rect;
use crate::fun::{self, TextStyle};
use image::{GrayImage, Rgba, RgbaImage, imageops};
use rayon::prelude::*;

/// Small, fast random numbers (not for security).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0..1
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn shrink(img: &RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img.clone();
    }
    let k = max as f32 / w.max(h) as f32;
    imageops::resize(img, ((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1), imageops::FilterType::Triangle)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ===================================================================== time machine

/// Looks from past decades, each with matching grain and wear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Era {
    Twenties,
    Fifties,
    Seventies,
    Eighties,
    Nineties,
}

impl Era {
    pub const ALL: [Era; 5] = [Era::Twenties, Era::Fifties, Era::Seventies, Era::Eighties, Era::Nineties];

    pub fn name(self) -> &'static str {
        match self {
            Era::Twenties => "1920s",
            Era::Fifties => "1950s",
            Era::Seventies => "1970s",
            Era::Eighties => "1980s",
            Era::Nineties => "1990s",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Era::Twenties => "Silent-film sepia with scratches and dust",
            Era::Fifties => "Rich Kodachrome colour on a white-bordered print",
            Era::Seventies => "Warm, faded film with an orange light leak",
            Era::Eighties => "VHS tape: colour fringes, scan lines and PLAY",
            Era::Nineties => "Disposable camera flash with a date stamp",
        }
    }

    /// Apply the look. `seed` varies the random wear (scratches, dates…).
    pub fn apply(self, img: &RgbaImage, seed: u32) -> RgbaImage {
        let (w, h) = img.dimensions();
        let short = w.min(h).max(1) as f32;
        let s = short / 1000.0; // scale for sizes in pixels
        match self {
            Era::Twenties => {
                let toned = map_rgb(img, |c| {
                    let l = smoothstep(0.02, 0.98, luma(c));
                    [l * 1.0 + 0.04, l * 0.93 + 0.02, l * 0.78]
                });
                // Old lenses were soft.
                let soft = fun::soft_blur(&toned, (1.6 * s).max(0.8));
                let mut out = blend(&toned, &soft, 0.7);
                // Uneven exposure, like hand-cranked film.
                let mut rng = Rng::new(seed as u64 + 1);
                let phase = rng.f() * std::f32::consts::TAU;
                let wobble = 0.07 + rng.f() * 0.05;
                out.par_chunks_mut(w as usize * 4).for_each(|row| {
                    for (x, p) in row.chunks_mut(4).enumerate() {
                        let k = 1.0 - wobble * (0.5 + 0.5 * ((x as f32 / w as f32) * 3.1 + phase).sin());
                        for v in &mut p[..3] {
                            *v = (*v as f32 * k) as u8;
                        }
                    }
                });
                let mut out = adjust::add_noise(&adjust::vignette(&out, 70.0), 16.0, seed);
                scratches(&mut out, &mut rng, s);
                dust(&mut out, &mut rng, s, 60);
                out
            }
            Era::Fifties => {
                let v = map_rgb(img, |c| {
                    let l = luma(c);
                    let sat = |v: f32| l + (v - l) * 1.3;
                    let [r, g, b] = [sat(c[0]), sat(c[1]), sat(c[2])];
                    let t = smoothstep(0.2, 0.9, l);
                    // Contrasty, with warm highlights and slightly cyan shadows.
                    let curve = |v: f32| (v - 0.5) * 1.12 + 0.5;
                    [curve(r) + 0.04 * t - 0.02 * (1.0 - t), curve(g) + 0.01, curve(b) - 0.04 * t + 0.03 * (1.0 - t)]
                });
                let mut out = adjust::add_noise(&adjust::vignette(&v, 18.0), 5.0, seed);
                print_border(&mut out, (36.0 * s).max(4.0), Rgba([246, 242, 230, 255]));
                out
            }
            Era::Seventies => {
                let v = map_rgb(img, |c| {
                    let l = luma(c);
                    let desat = |v: f32| l + (v - l) * 0.78;
                    let [r, g, b] = [desat(c[0]), desat(c[1]), desat(c[2])];
                    let shadow = 1.0 - smoothstep(0.0, 0.5, l);
                    [0.09 + r * 0.9 + 0.03 * shadow, 0.06 + g * 0.84, 0.05 + b * 0.68 + 0.05 * shadow]
                });
                let mut out = adjust::add_noise(&adjust::vignette(&v, 30.0), 9.0, seed);
                let mut rng = Rng::new(seed as u64 + 7);
                let corner = (rng.next() % 4) as u32;
                light_leak(&mut out, corner, [255.0, 110.0, 40.0], 0.55);
                out
            }
            Era::Eighties => {
                let sat = adjust::hue_saturation(img, 0.0, 30.0, 0.0);
                let v = map_rgb(&sat, |c| {
                    let l = luma(c);
                    let t = smoothstep(0.1, 0.9, l);
                    // Magenta highlights, blue shadows, slightly crushed contrast.
                    [c[0] * 0.92 + 0.06 * t + 0.02, c[1] * 0.88 + 0.03, c[2] * 0.9 + 0.08 * (1.0 - t) + 0.03 * t]
                });
                // Tape blur is horizontal; colours bleed sideways.
                let mut out = fringe(&v, (3.0 * s).max(1.0) as i32);
                let line = (3.0 * s).max(2.0) as usize;
                out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
                    if y % (line * 2) < line {
                        for p in row.chunks_mut(4) {
                            for v in &mut p[..3] {
                                *v = (*v as f32 * 0.9) as u8;
                            }
                        }
                    }
                });
                let mut out = adjust::add_noise(&out, 7.0, seed);
                let mut rng = Rng::new(seed as u64 + 3);
                let (mm, ss) = (rng.next() % 60, rng.next() % 60);
                let white = TextStyle { color: Rgba([245, 245, 245, 255]), outline: None, background: None, bold: true, shadow: true };
                stamp(&mut out, "PLAY", 46.0 * s, &white, (0.05, 0.05), false);
                stamp(&mut out, &format!("SP  0:{mm:02}:{ss:02}"), 38.0 * s, &white, (0.05, 0.93), false);
                out
            }
            Era::Nineties => {
                let v = adjust::brightness_contrast(&adjust::hue_saturation(img, 0.0, 22.0, 0.0), 0.0, 16.0);
                let v = map_rgb(&v, |c| {
                    let l = luma(c);
                    let shadow = 1.0 - smoothstep(0.0, 0.45, l);
                    [c[0] - 0.02 * shadow, c[1] + 0.035 * shadow, c[2] - 0.01 * shadow]
                });
                // On-camera flash: bright middle, dark edges.
                let mut out = adjust::vignette(&v, 50.0);
                let (cx, cy, r) = (w as f32 / 2.0, h as f32 / 2.0, short * 0.6);
                out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
                    for (x, p) in row.chunks_mut(4).enumerate() {
                        let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() / r;
                        let k = 1.0 + 0.14 * (1.0 - d).max(0.0);
                        for v in &mut p[..3] {
                            *v = (*v as f32 * k).min(255.0) as u8;
                        }
                    }
                });
                let mut out = adjust::add_noise(&out, 8.0, seed);
                let mut rng = Rng::new(seed as u64 + 9);
                let date = format!("'9{} {} {}", rng.next() % 10, 1 + rng.next() % 12, 1 + rng.next() % 28);
                let orange = TextStyle { color: Rgba([255, 150, 40, 255]), outline: None, background: None, bold: false, shadow: false };
                stamp(&mut out, &date, 52.0 * s, &orange, (0.95, 0.94), true);
                out
            }
        }
    }
}

fn blend(a: &RgbaImage, b: &RgbaImage, t: f32) -> RgbaImage {
    let mut out = a.clone();
    out.par_chunks_mut(4).zip(b.par_chunks(4)).for_each(|(p, q)| {
        for c in 0..3 {
            p[c] = (p[c] as f32 + (q[c] as f32 - p[c] as f32) * t).round() as u8;
        }
    });
    out
}

/// Thin light vertical lines, like scratched film.
fn scratches(img: &mut RgbaImage, rng: &mut Rng, s: f32) {
    let (w, h) = img.dimensions();
    let n = 3 + rng.next() % 5;
    for _ in 0..n {
        let x0 = rng.f() * w as f32;
        let (y0, y1) = ((rng.f() * 0.5 * h as f32) as u32, ((0.5 + rng.f() * 0.5) * h as f32) as u32);
        let width = (s * (1.0 + rng.f() * 1.5)).max(1.0) as u32;
        let drift = (rng.f() - 0.5) * 0.02;
        let bright = rng.next() % 3 != 0;
        for y in y0..y1.min(h) {
            let x = (x0 + drift * y as f32) as i64;
            for dx in 0..width as i64 {
                if let Some(p) = (x + dx).try_into().ok().filter(|&x: &u32| x < w).map(|x| img.get_pixel_mut(x, y)) {
                    for v in &mut p.0[..3] {
                        *v = if bright { (*v as f32 * 0.5 + 120.0) as u8 } else { (*v as f32 * 0.55) as u8 };
                    }
                }
            }
        }
    }
}

/// Specks of dust and hair.
fn dust(img: &mut RgbaImage, rng: &mut Rng, s: f32, count: u32) {
    let (w, h) = img.dimensions();
    for _ in 0..count {
        let (cx, cy) = (rng.f() * w as f32, rng.f() * h as f32);
        let r = (s * (0.8 + rng.f() * 3.0)).max(0.7);
        let dark = rng.next() % 2 == 0;
        let ri = r.ceil() as i64;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                if ((dx * dx + dy * dy) as f32) > r * r {
                    continue;
                }
                let (x, y) = (cx as i64 + dx, cy as i64 + dy);
                if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                    continue;
                }
                let p = img.get_pixel_mut(x as u32, y as u32);
                for v in &mut p.0[..3] {
                    *v = if dark { (*v as f32 * 0.35) as u8 } else { (*v as f32 * 0.4 + 150.0) as u8 };
                }
            }
        }
    }
}

/// A rounded white border, like an old photo print (drawn inside the picture).
fn print_border(img: &mut RgbaImage, width: f32, paper: Rgba<u8>) {
    let (w, h) = img.dimensions();
    let r = width * 1.2;
    img.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        let y = y as f32 + 0.5;
        for (x, p) in row.chunks_mut(4).enumerate() {
            let x = x as f32 + 0.5;
            // Distance inside the rounded inner rectangle (negative = inside).
            let qx = (width + r - x).max(x - (w as f32 - width - r)).max(0.0);
            let qy = (width + r - y).max(y - (h as f32 - width - r)).max(0.0);
            let d = (qx * qx + qy * qy).sqrt() - r;
            let t = (d + 0.5).clamp(0.0, 1.0);
            if t > 0.0 {
                for c in 0..3 {
                    p[c] = (p[c] as f32 * (1.0 - t) + paper[c] as f32 * t) as u8;
                }
            }
        }
    });
}

/// A warm glow coming in from one corner (screen blend).
fn light_leak(img: &mut RgbaImage, corner: u32, color: [f32; 3], strength: f32) {
    let (w, h) = img.dimensions();
    let (cx, cy) = (if corner % 2 == 0 { 0.0 } else { w as f32 }, if corner < 2 { 0.0 } else { h as f32 });
    let r = w.max(h) as f32 * 0.7;
    img.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for (x, p) in row.chunks_mut(4).enumerate() {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() / r;
            let t = (1.0 - d).max(0.0).powf(1.6) * strength;
            for c in 0..3 {
                let a = p[c] as f32 / 255.0;
                let b = color[c] / 255.0 * t;
                p[c] = ((1.0 - (1.0 - a) * (1.0 - b)) * 255.0) as u8;
            }
        }
    });
}

/// Shift red one way and blue the other (VHS colour bleed).
fn fringe(img: &RgbaImage, shift: i32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = img.clone();
    out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        let src = &img.as_raw()[y * w as usize * 4..(y + 1) * w as usize * 4];
        for x in 0..w as i32 {
            let rx = (x - shift).clamp(0, w as i32 - 1) as usize;
            let bx = (x + shift).clamp(0, w as i32 - 1) as usize;
            row[x as usize * 4] = src[rx * 4];
            row[x as usize * 4 + 2] = src[bx * 4 + 2];
        }
    });
    let _ = h;
    out
}

/// Draw a line of text at a relative position (0..1). `glow` adds a soft halo.
fn stamp(img: &mut RgbaImage, text: &str, size: f32, style: &TextStyle, at: (f32, f32), glow: bool) {
    let Some(t) = fun::render_text(text, size.max(9.0), style) else { return };
    let (w, h) = img.dimensions();
    let x = (at.0 * w as f32 - t.width() as f32 * at.0) as i64;
    let y = (at.1 * h as f32 - t.height() as f32 * at.1) as i64;
    if glow {
        let mut halo = imageops::blur(&t, (size * 0.12).max(1.0));
        for p in halo.pixels_mut() {
            p[3] = (p[3] as f32 * 0.8) as u8;
        }
        imageops::overlay(img, &halo, x, y);
    }
    imageops::overlay(img, &t, x, y);
}

// ===================================================================== colour match

/// sRGB byte → linear light.
fn lin_table() -> [f32; 256] {
    let mut t = [0.0; 256];
    for (i, v) in t.iter_mut().enumerate() {
        let c = i as f32 / 255.0;
        *v = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    }
    t
}

fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn oklab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_oklab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

/// Mean and spread of each Oklab channel.
fn lab_stats(img: &RgbaImage) -> ([f32; 3], [f32; 3]) {
    let small = shrink(img, 256);
    let lin = lin_table();
    let mut sum = [0.0f64; 3];
    let mut sq = [0.0f64; 3];
    let mut n = 0.0f64;
    for p in small.pixels().filter(|p| p[3] > 16) {
        let lab = oklab([lin[p[0] as usize], lin[p[1] as usize], lin[p[2] as usize]]);
        for c in 0..3 {
            sum[c] += lab[c] as f64;
            sq[c] += (lab[c] as f64).powi(2);
        }
        n += 1.0;
    }
    let n = n.max(1.0);
    let mean = [0, 1, 2].map(|c| (sum[c] / n) as f32);
    let sd = [0, 1, 2].map(|c| ((sq[c] / n - (sum[c] / n).powi(2)).max(0.0).sqrt() as f32).max(1e-4));
    (mean, sd)
}

/// A 3D colour lookup table (N×N×N), for applying any colour mapping quickly.
pub struct Lut {
    n: usize,
    data: Vec<[f32; 3]>,
}

impl Lut {
    const N: usize = 33;

    fn build(f: impl Fn([f32; 3]) -> [f32; 3] + Sync) -> Self {
        let n = Self::N;
        let data = (0..n * n * n)
            .into_par_iter()
            .map(|i| {
                let (r, g, b) = (i % n, (i / n) % n, i / (n * n));
                let k = (n - 1) as f32;
                f([r as f32 / k, g as f32 / k, b as f32 / k])
            })
            .collect();
        Self { n, data }
    }

    fn get(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.n;
        let k = (n - 1) as f32;
        let pos = c.map(|v| (v.clamp(0.0, 1.0) * k).min(k - 0.0001));
        let i = pos.map(|v| v as usize);
        let f = [pos[0] - i[0] as f32, pos[1] - i[1] as f32, pos[2] - i[2] as f32];
        let at = |r: usize, g: usize, b: usize| self.data[r + g * n + b * n * n];
        let mut out = [0.0; 3];
        for (dr, wr) in [(0, 1.0 - f[0]), (1, f[0])] {
            for (dg, wg) in [(0, 1.0 - f[1]), (1, f[1])] {
                for (db, wb) in [(0, 1.0 - f[2]), (1, f[2])] {
                    let w = wr * wg * wb;
                    if w > 0.0 {
                        let v = at(i[0] + dr, i[1] + dg, i[2] + db);
                        for c in 0..3 {
                            out[c] += v[c] * w;
                        }
                    }
                }
            }
        }
        out
    }

    /// Apply to every pixel, mixed with the original by `strength` (0..=1).
    pub fn apply(&self, img: &RgbaImage, strength: f32) -> RgbaImage {
        let t = strength.clamp(0.0, 1.0);
        map_rgb(img, |c| {
            let o = self.get(c);
            [c[0] + (o[0] - c[0]) * t, c[1] + (o[1] - c[1]) * t, c[2] + (o[2] - c[2]) * t]
        })
    }
}

/// Make a colour mapping that gives `img` the colours and mood of `reference`.
pub fn color_match(img: &RgbaImage, reference: &RgbaImage) -> Lut {
    let (ms, ss) = lab_stats(img);
    let (mr, sr) = lab_stats(reference);
    // Don't stretch so far that a flat photo turns into noise.
    let k = [0, 1, 2].map(|c| (sr[c] / ss[c]).clamp(0.4, 2.5));
    Lut::build(|c| {
        let lin = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        let lab = oklab(lin);
        let out = [0, 1, 2].map(|i| (lab[i] - ms[i]) * k[i] + mr[i]);
        from_oklab(out).map(to_srgb)
    })
}

// ===================================================================== smart crop

/// Shapes people crop to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropShape {
    pub name: &'static str,
    /// Width ÷ height.
    pub aspect: f32,
    /// Prints can be turned to match the photo.
    pub rotatable: bool,
}

pub const CROP_SHAPES: [CropShape; 7] = [
    CropShape { name: "Instagram square", aspect: 1.0, rotatable: false },
    CropShape { name: "Instagram portrait", aspect: 0.8, rotatable: false },
    CropShape { name: "Story / Reel", aspect: 9.0 / 16.0, rotatable: false },
    CropShape { name: "Widescreen", aspect: 16.0 / 9.0, rotatable: false },
    CropShape { name: "4×6 print", aspect: 1.5, rotatable: true },
    CropShape { name: "5×7 print", aspect: 1.4, rotatable: true },
    CropShape { name: "8×10 print", aspect: 1.25, rotatable: true },
];

impl CropShape {
    /// The aspect to use for a `w`×`h` photo (prints turn to match it).
    pub fn aspect_for(&self, w: u32, h: u32) -> f32 {
        if self.rotatable && h > w { 1.0 / self.aspect } else { self.aspect }
    }
}

/// How interesting each part of the picture is: detail, colour, skin, plus a
/// gentle pull towards the middle.
fn interest_map(img: &RgbaImage) -> (Vec<f32>, u32, u32) {
    let (w, h) = img.dimensions();
    let lum: Vec<f32> = img.pixels().map(|p| luma([p[0] as f32, p[1] as f32, p[2] as f32]) / 255.0).collect();
    let mut m = vec![0.0f32; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let at = |x: u32, y: u32| lum[(y * w + x) as usize];
            let gx = at((x + 1).min(w - 1), y) - at(x.saturating_sub(1), y);
            let gy = at(x, (y + 1).min(h - 1)) - at(x, y.saturating_sub(1));
            let edge = (gx * gx + gy * gy).sqrt();
            let p = img.get_pixel(x, y);
            let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
            let sat = (r.max(g).max(b) - r.min(g).min(b)) / 255.0;
            let skin = r > 95.0 && g > 40.0 && b > 20.0 && r > g && r > b && r - g > 15.0 && (r - b) < 170.0;
            let dx = x as f32 / w as f32 - 0.5;
            let dy = y as f32 / h as f32 - 0.5;
            let centre = 1.0 - (dx * dx + dy * dy).sqrt() * 1.4;
            m[i] = edge * 2.0 + sat * 0.35 + if skin { 0.5 } else { 0.0 } + centre.max(0.0) * 0.12;
        }
    }
    // Smooth a little so one sharp edge doesn't win on its own.
    let g = GrayImage::from_raw(w, h, m.iter().map(|v| (v.min(1.0) * 255.0) as u8).collect()).unwrap();
    let g = imageops::blur(&g, 2.0);
    (g.pixels().map(|p| p[0] as f32 / 255.0 + 0.01).collect(), w, h)
}

/// The best crop of `aspect` (width ÷ height) for the picture.
pub fn suggest_crop(img: &RgbaImage, aspect: f32) -> Rect {
    let (fw, fh) = img.dimensions();
    let small = shrink(img, 160);
    let (map, w, h) = interest_map(&small);
    // Summed-area table for quick window totals.
    let sw = w as usize + 1;
    let mut sat = vec![0.0f64; sw * (h as usize + 1)];
    for y in 0..h as usize {
        let mut row = 0.0;
        for x in 0..w as usize {
            row += map[y * w as usize + x] as f64;
            sat[(y + 1) * sw + x + 1] = sat[y * sw + x + 1] + row;
        }
    }
    let sum = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let (x0, y0) = (x0.round().clamp(0.0, w as f32) as usize, y0.round().clamp(0.0, h as f32) as usize);
        let (x1, y1) = (x1.round().clamp(0.0, w as f32) as usize, y1.round().clamp(0.0, h as f32) as usize);
        sat[y1 * sw + x1] - sat[y0 * sw + x1] - sat[y1 * sw + x0] + sat[y0 * sw + x0]
    };
    let total = sum(0.0, 0.0, w as f32, h as f32).max(1e-6);
    let mean = total / (w * h) as f64;
    let (bw, bh) = if w as f32 / h as f32 > aspect { (h as f32 * aspect, h as f32) } else { (w as f32, w as f32 / aspect) };
    let mut best = (f64::MIN, 0.0f32, 0.0f32, 1.0f32);
    for scale in [1.0f32, 0.9, 0.8, 0.7] {
        let (cw, ch) = (bw * scale, bh * scale);
        let steps_x = ((w as f32 - cw) / 1.5).ceil().max(0.0) as usize;
        let steps_y = ((h as f32 - ch) / 1.5).ceil().max(0.0) as usize;
        for iy in 0..=steps_y {
            for ix in 0..=steps_x {
                let x = if steps_x == 0 { (w as f32 - cw) / 2.0 } else { (w as f32 - cw) * ix as f32 / steps_x as f32 };
                let y = if steps_y == 0 { (h as f32 - ch) / 2.0 } else { (h as f32 - ch) * iy as f32 / steps_y as f32 };
                let inside = sum(x, y, x + cw, y + ch) / total;
                // Penalise cutting through busy areas at the edges of the crop.
                let band = 1.5;
                let border = (sum(x, y, x + band, y + ch) + sum(x + cw - band, y, x + cw, y + ch)) / (band as f64 * ch as f64)
                    + (sum(x, y, x + cw, y + band) + sum(x, y + ch - band, x + cw, y + ch)) / (band as f64 * cw as f64);
                let edge_pen = (border / 4.0 / mean - 1.0).max(0.0) * 0.04;
                let area = (cw * ch) as f64 / (w * h) as f64;
                let score = inside - 0.45 * (1.0 - area) - edge_pen;
                if score > best.0 {
                    best = (score, x, y, scale);
                }
            }
        }
    }
    let (kx, ky) = (fw as f32 / w as f32, fh as f32 / h as f32);
    let (_, x, y, scale) = best;
    let (mut cw, mut ch) = ((bw * scale * kx).round() as u32, (bh * scale * ky).round() as u32);
    // Make the full-size crop exactly the right shape.
    if (cw as f32 / ch as f32) > aspect {
        cw = (ch as f32 * aspect).round() as u32;
    } else {
        ch = (cw as f32 / aspect).round() as u32;
    }
    let (cw, ch) = (cw.clamp(1, fw), ch.clamp(1, fh));
    let x = ((x * kx).round() as u32).min(fw - cw);
    let y = ((y * ky).round() as u32).min(fh - ch);
    Rect { x, y, w: cw, h: ch }
}

// ===================================================================== recipe codes

/// A colour-and-tone recipe: a 3×4 colour matrix followed by a curve per channel.
/// Learned from a before/after pair, so it captures looks, adjustments, eras,
/// colour matches… anything that changes colours across the whole photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    matrix: [[f32; 4]; 3],
    curves: [[u8; Recipe::POINTS]; 3],
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |a, (i, &b)| a | (b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let vals: Vec<u32> = s.bytes().filter(|c| !c.is_ascii_whitespace()).map(|c| B64.iter().position(|&b| b == c).map(|v| v as u32)).collect::<Option<_>>()?;
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let n = chunk.iter().enumerate().fold(0u32, |a, (i, &v)| a | v << (18 - 6 * i));
        for i in 0..chunk.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

/// Solve a 4×4 linear system (Gaussian elimination with pivoting).
fn solve4(mut a: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for i in 0..4 {
        let p = (i..4).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
        if a[p][i].abs() < 1e-12 {
            return None;
        }
        a.swap(i, p);
        b.swap(i, p);
        for r in 0..4 {
            if r != i {
                let f = a[r][i] / a[i][i];
                for c in 0..4 {
                    a[r][c] -= f * a[i][c];
                }
                b[r] -= f * b[i];
            }
        }
    }
    Some([0, 1, 2, 3].map(|i| b[i] / a[i][i]))
}

impl Recipe {
    const POINTS: usize = 17;
    const PREFIX: &'static str = "RPE1-";

    pub fn identity() -> Self {
        let mut curves = [[0u8; Self::POINTS]; 3];
        for c in &mut curves {
            for (i, v) in c.iter_mut().enumerate() {
                *v = (i as f32 / (Self::POINTS - 1) as f32 * 255.0).round() as u8;
            }
        }
        Self { matrix: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], curves }
    }

    /// Learn the recipe that turns `before` into `after` (same size).
    pub fn learn(before: &RgbaImage, after: &RgbaImage) -> Option<Self> {
        if before.dimensions() != after.dimensions() {
            return None;
        }
        let (w, h) = before.dimensions();
        let step = ((w as f64 * h as f64 / 60_000.0).sqrt().ceil() as u32).max(1);
        let mut pairs = Vec::new();
        for y in (0..h).step_by(step as usize) {
            for x in (0..w).step_by(step as usize) {
                let (p, q) = (before.get_pixel(x, y), after.get_pixel(x, y));
                if p[3] > 16 {
                    pairs.push(([p[0], p[1], p[2]].map(|v| v as f64 / 255.0), [q[0], q[1], q[2]].map(|v| v as f64 / 255.0)));
                }
            }
        }
        if pairs.len() < 16 {
            return None;
        }
        // 1. Least-squares colour matrix (with a gentle pull towards "no change").
        let mut ata = [[0.0f64; 4]; 4];
        let mut atb = [[0.0f64; 4]; 3];
        for (i, o) in &pairs {
            let v = [i[0], i[1], i[2], 1.0];
            for r in 0..4 {
                for c in 0..4 {
                    ata[r][c] += v[r] * v[c];
                }
                for ch in 0..3 {
                    atb[ch][r] += v[r] * o[ch];
                }
            }
        }
        let ridge = pairs.len() as f64 * 1e-3;
        for (r, row) in ata.iter_mut().enumerate().take(3) {
            row[r] += ridge;
        }
        let mut matrix = [[0.0f32; 4]; 3];
        for ch in 0..3 {
            let mut b = atb[ch];
            b[ch] += ridge;
            let sol = solve4(ata, b)?;
            matrix[ch] = sol.map(|v| v.clamp(-7.9, 7.9) as f32);
        }
        // Store the matrix at the precision the code keeps, so the curves fit what will be decoded.
        for row in &mut matrix {
            for v in row.iter_mut() {
                *v = (*v * 4096.0).round() / 4096.0;
            }
        }
        // 2. A tone curve per channel for what the matrix can't do (contrast, fades…).
        let n = Self::POINTS;
        // Fit what the matrix leaves over, so "no change" stays exactly no change.
        let mut acc = [[(0.0f64, 0.0f64); Self::POINTS]; 3];
        for (i, o) in &pairs {
            let m = Self::mat(&matrix, [i[0] as f32, i[1] as f32, i[2] as f32]);
            for ch in 0..3 {
                let x = m[ch].clamp(0.0, 1.0) as f64;
                let pos = x * (n - 1) as f64;
                let k = (pos as usize).min(n - 2);
                let f = pos - k as f64;
                acc[ch][k].0 += (1.0 - f) * (o[ch] - x);
                acc[ch][k].1 += 1.0 - f;
                acc[ch][k + 1].0 += f * (o[ch] - x);
                acc[ch][k + 1].1 += f;
            }
        }
        let mut curves = [[0u8; Self::POINTS]; 3];
        for ch in 0..3 {
            let known: Vec<(usize, f64)> = (0..n).filter(|&k| acc[ch][k].1 > 0.5).map(|k| (k, acc[ch][k].0 / acc[ch][k].1)).collect();
            for k in 0..n {
                let x = k as f64 / (n - 1) as f64;
                // Gaps take the nearest known shift (or a blend of the two either side).
                let below = known.iter().rev().find(|(kk, _)| *kk <= k);
                let above = known.iter().find(|(kk, _)| *kk >= k);
                let shift = match (below, above) {
                    (Some(&(a, va)), Some(&(b, vb))) if b > a => va + (vb - va) * (k - a) as f64 / (b - a) as f64,
                    (Some(&(_, v)), _) | (None, Some(&(_, v))) => v,
                    (None, None) => 0.0,
                };
                curves[ch][k] = ((x + shift).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        Some(Self { matrix, curves })
    }

    fn mat(m: &[[f32; 4]; 3], c: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|r| m[r][0] * c[0] + m[r][1] * c[1] + m[r][2] * c[2] + m[r][3])
    }

    fn map(&self, c: [f32; 3]) -> [f32; 3] {
        let m = Self::mat(&self.matrix, c);
        let n = Self::POINTS;
        [0, 1, 2].map(|ch| {
            let pos = m[ch].clamp(0.0, 1.0) * (n - 1) as f32;
            let k = (pos as usize).min(n - 2);
            let f = pos - k as f32;
            (self.curves[ch][k] as f32 * (1.0 - f) + self.curves[ch][k + 1] as f32 * f) / 255.0
        })
    }

    /// Apply to a photo, mixed with the original by `strength` (0..=1).
    pub fn apply(&self, img: &RgbaImage, strength: f32) -> RgbaImage {
        let t = strength.clamp(0.0, 1.0);
        map_rgb(img, |c| {
            let o = self.map(c);
            [c[0] + (o[0] - c[0]) * t, c[1] + (o[1] - c[1]) * t, c[2] + (o[2] - c[2]) * t]
        })
    }

    /// Does this recipe change anything noticeable?
    pub fn is_identity(&self) -> bool {
        (0..=16).all(|i| {
            let v = i as f32 / 16.0;
            [[v, 0.2, 0.8], [0.8, v, 0.2], [0.2, 0.8, v], [v, v, v]].iter().all(|&c| {
                let o = self.map(c);
                (0..3).all(|k| (o[k] - c[k]).abs() < 4.0 / 255.0)
            })
        })
    }

    /// A short code like `RPE1-AbC…` that can be pasted anywhere.
    pub fn to_code(&self) -> String {
        let mut bytes = Vec::with_capacity(24 + 3 * Self::POINTS);
        for row in &self.matrix {
            for &v in row {
                bytes.extend_from_slice(&((v * 4096.0).round() as i16).to_le_bytes());
            }
        }
        for c in &self.curves {
            bytes.extend_from_slice(c);
        }
        format!("{}{}", Self::PREFIX, b64_encode(&bytes))
    }

    /// Read a code (whitespace and surrounding text are ignored).
    pub fn from_code(text: &str) -> Option<Self> {
        let start = text.find(Self::PREFIX)? + Self::PREFIX.len();
        let body: String = text[start..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        let bytes = b64_decode(&body)?;
        if bytes.len() != 24 + 3 * Self::POINTS {
            return None;
        }
        let mut matrix = [[0.0f32; 4]; 3];
        for (i, v) in matrix.iter_mut().flatten().enumerate() {
            *v = i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]) as f32 / 4096.0;
        }
        let mut curves = [[0u8; Self::POINTS]; 3];
        for (ch, c) in curves.iter_mut().enumerate() {
            c.copy_from_slice(&bytes[24 + ch * Self::POINTS..24 + (ch + 1) * Self::POINTS]);
        }
        Some(Self { matrix, curves })
    }
}

// ===================================================================== hidden messages

const SECRET_MAGIC: &[u8; 3] = b"RPE";
const SECRET_CHECK: &[u8; 2] = b"ok";

#[derive(Debug, PartialEq, Eq)]
pub enum SecretError {
    TooLong { max_chars: usize },
    NoMessage,
    NeedsPassword,
    WrongPassword,
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretError::TooLong { max_chars } => write!(f, "That's too long for this photo (about {max_chars} letters fit)."),
            SecretError::NoMessage => write!(f, "No hidden message in this photo."),
            SecretError::NeedsPassword => write!(f, "This message is locked. Type the password."),
            SecretError::WrongPassword => write!(f, "That password isn't right."),
        }
    }
}

/// Scramble bytes with a password (simple and reversible; it hides the text from
/// casual readers, it isn't bank-grade encryption).
fn scramble(data: &mut [u8], password: &str) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in password.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    let mut rng = Rng::new(h);
    for b in data {
        *b ^= rng.next() as u8;
    }
}

/// The bits we may change: the lowest bit of R, G and B of every solid pixel.
fn bit_slots(img: &RgbaImage) -> impl Iterator<Item = usize> + '_ {
    img.as_raw().chunks(4).enumerate().filter(|(_, p)| p[3] == 255).flat_map(|(i, _)| [i * 4, i * 4 + 1, i * 4 + 2])
}

/// How many letters (bytes) fit in the photo.
pub fn secret_capacity(img: &RgbaImage) -> usize {
    (bit_slots(img).count() / 8).saturating_sub(8 + SECRET_CHECK.len())
}

/// Hide `message` in the photo. It survives PNG files but not JPEG.
pub fn hide_message(img: &RgbaImage, message: &str, password: &str) -> Result<RgbaImage, SecretError> {
    let max = secret_capacity(img);
    let mut body = SECRET_CHECK.to_vec();
    body.extend_from_slice(message.as_bytes());
    if body.len() - SECRET_CHECK.len() > max {
        return Err(SecretError::TooLong { max_chars: max });
    }
    let locked = !password.is_empty();
    if locked {
        scramble(&mut body, password);
    }
    let mut data = SECRET_MAGIC.to_vec();
    data.push(if locked { 0x11 } else { 0x10 });
    data.extend_from_slice(&(body.len() as u32).to_le_bytes());
    data.extend_from_slice(&body);
    let slots: Vec<usize> = bit_slots(img).take(data.len() * 8).collect();
    let mut out = img.clone();
    let raw: &mut [u8] = &mut out;
    for (k, &slot) in slots.iter().enumerate() {
        let bit = (data[k / 8] >> (7 - k % 8)) & 1;
        raw[slot] = (raw[slot] & !1) | bit;
    }
    Ok(out)
}

fn read_bits(img: &RgbaImage, skip_bytes: usize, bytes: usize) -> Vec<u8> {
    let raw = img.as_raw();
    let mut out = vec![0u8; bytes];
    for (k, slot) in bit_slots(img).skip(skip_bytes * 8).take(bytes * 8).enumerate() {
        out[k / 8] |= (raw[slot] & 1) << (7 - k % 8);
    }
    out
}

/// Is there a hidden message (without reading it)? Returns whether it's locked.
pub fn has_message(img: &RgbaImage) -> Option<bool> {
    let head = read_bits(img, 0, 8);
    if &head[..3] != SECRET_MAGIC || head[3] & 0xF0 != 0x10 {
        return None;
    }
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    (len >= SECRET_CHECK.len() && len <= secret_capacity(img) + SECRET_CHECK.len()).then_some(head[3] & 1 == 1)
}

/// Read the hidden message.
pub fn reveal_message(img: &RgbaImage, password: &str) -> Result<String, SecretError> {
    let locked = has_message(img).ok_or(SecretError::NoMessage)?;
    if locked && password.is_empty() {
        return Err(SecretError::NeedsPassword);
    }
    let head = read_bits(img, 0, 8);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let mut body = read_bits(img, 8, len);
    if locked {
        scramble(&mut body, password);
    }
    if &body[..2] != SECRET_CHECK {
        return Err(if locked { SecretError::WrongPassword } else { SecretError::NoMessage });
    }
    Ok(String::from_utf8_lossy(&body[2..]).into_owned())
}

// ===================================================================== living photos

/// How the moving part of a living photo moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// Drift sideways, like clouds.
    Drift { left: bool },
    /// Pour downwards, like a waterfall.
    Pour,
    /// Gentle ripples, like a lake or the sea.
    Ripple,
    /// Rise upwards, like smoke or steam.
    Rise,
}

impl Motion {
    pub const ALL: [Motion; 5] = [Motion::Drift { left: false }, Motion::Drift { left: true }, Motion::Ripple, Motion::Pour, Motion::Rise];

    pub fn name(self) -> &'static str {
        match self {
            Motion::Drift { left: false } => "☁ Clouds →",
            Motion::Drift { left: true } => "☁ Clouds ←",
            Motion::Pour => "💧 Waterfall",
            Motion::Ripple => "🌊 Water ripples",
            Motion::Rise => "♨ Steam / smoke",
        }
    }
}

fn sample(img: &RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = img.dimensions();
    let x = x.clamp(0.0, w as f32 - 1.0);
    let y = y.clamp(0.0, h as f32 - 1.0);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    [0, 1, 2, 3].map(|i| {
        let top = a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx;
        let bot = c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx;
        top * (1.0 - fy) + bot * fy
    })
}

/// A default area to animate when nothing is selected: the sky for clouds,
/// the bottom of the picture for water.
pub fn default_motion_mask(img: &RgbaImage, motion: Motion) -> GrayImage {
    let (w, h) = img.dimensions();
    match motion {
        Motion::Drift { .. } => fun::detect_sky(img).map(|m| imageops::resize(&m, w, h, imageops::FilterType::Triangle)).unwrap_or_else(|| {
            GrayImage::from_fn(w, h, |_, y| image::Luma([(255.0 * (1.0 - smoothstep(0.3, 0.5, y as f32 / h as f32))) as u8]))
        }),
        Motion::Ripple | Motion::Pour => {
            // Water is usually at the bottom and roughly one colour: move the lower part
            // of the picture where it looks like the bottom edge.
            let strip: Vec<&Rgba<u8>> = img.pixels().skip((w * (h - (h / 8).max(1))) as usize).collect();
            let n = strip.len().max(1) as f32;
            let avg = [0, 1, 2].map(|c| strip.iter().map(|p| p[c] as f32).sum::<f32>() / n);
            let spread = ([0, 1, 2].map(|c| strip.iter().map(|p| (p[c] as f32 - avg[c]).powi(2)).sum::<f32>() / n).iter().sum::<f32>()).sqrt();
            let limit = (spread * 2.0).clamp(40.0, 120.0);
            let mask = GrayImage::from_fn(w, h, |x, y| {
                let p = img.get_pixel(x, y);
                let d = ([0, 1, 2].map(|c| (p[c] as f32 - avg[c]).powi(2)).iter().sum::<f32>()).sqrt();
                let like = 1.0 - smoothstep(limit * 0.6, limit, d);
                image::Luma([(255.0 * like * smoothstep(0.45, 0.62, y as f32 / h as f32)) as u8])
            });
            imageops::blur(&mask, (w.min(h) as f32 / 150.0).max(0.8))
        }
        Motion::Rise => GrayImage::from_fn(w, h, |x, y| {
            let dx = x as f32 / w as f32 - 0.5;
            let t = (1.0 - (dx.abs() * 3.0)).max(0.0) * (1.0 - smoothstep(0.3, 0.7, y as f32 / h as f32));
            image::Luma([(255.0 * t) as u8])
        }),
    }
}

/// Make the frames of a seamless loop. `mask` (same size as `img`) says what moves;
/// `speed` 0.2..=3.
pub fn living_frames(img: &RgbaImage, mask: &GrayImage, motion: Motion, speed: f32, frames: usize) -> Vec<RgbaImage> {
    let (w, h) = img.dimensions();
    let mask = if mask.dimensions() == (w, h) { mask.clone() } else { imageops::resize(mask, w, h, imageops::FilterType::Triangle) };
    let mask = imageops::blur(&mask, (w.min(h) as f32 / 120.0).max(1.0));
    let short = w.min(h) as f32;
    (0..frames)
        .into_par_iter()
        .map(|f| {
            let p = f as f32 / frames as f32;
            let mut out = img.clone();
            out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
                for (x, px) in row.chunks_mut(4).enumerate() {
                    let m = mask.get_pixel(x as u32, y as u32)[0] as f32 / 255.0;
                    if m < 0.004 {
                        continue;
                    }
                    let (xf, yf) = (x as f32, y as f32);
                    let moved = match motion {
                        Motion::Ripple => {
                            let amp = short * 0.006 * speed.sqrt();
                            let wave = std::f32::consts::TAU;
                            let dx = amp * (wave * (yf / (short * 0.05) + p)).sin();
                            let dy = amp * 0.5 * (wave * (xf / (short * 0.11) - p)).sin();
                            sample(img, xf + dx, yf + dy)
                        }
                        _ => {
                            // Two copies offset along the flow, cross-faded so the end meets the start.
                            let dist = short * 0.06 * speed;
                            let (vx, vy) = match motion {
                                Motion::Drift { left } => (if left { -dist } else { dist }, 0.0),
                                Motion::Pour => (0.0, dist),
                                _ => (0.0, -dist),
                            };
                            let a = sample(img, xf - vx * p, yf - vy * p);
                            let b = sample(img, xf - vx * (p - 1.0), yf - vy * (p - 1.0));
                            [0, 1, 2, 3].map(|i| a[i] * (1.0 - p) + b[i] * p)
                        }
                    };
                    for c in 0..3 {
                        px[c] = (px[c] as f32 * (1.0 - m) + moved[c] * m).round().clamp(0.0, 255.0) as u8;
                    }
                }
            });
            out
        })
        .collect()
}

/// Encode frames as an endlessly looping animated GIF.
pub fn encode_gif(frames: &[RgbaImage], frame_ms: u32) -> Result<Vec<u8>, String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let mut bytes = Vec::new();
    {
        let mut enc = GifEncoder::new_with_speed(&mut bytes, 10);
        enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
        let delay = image::Delay::from_numer_denom_ms(frame_ms, 1);
        enc.encode_frames(frames.iter().map(|f| image::Frame::from_parts(f.clone(), 0, 0, delay))).map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, ((x + y) % 256) as u8, 255]))
    }

    #[test]
    fn eras_keep_size() {
        let img = photo(120, 80);
        for e in Era::ALL {
            let out = e.apply(&img, 3);
            assert_eq!(out.dimensions(), img.dimensions(), "{}", e.name());
            assert_ne!(out, img, "{}", e.name());
        }
    }

    #[test]
    fn secret_roundtrip() {
        let img = photo(64, 64);
        let out = hide_message(&img, "Meet at the café 🙂", "").unwrap();
        assert_eq!(has_message(&out), Some(false));
        assert_eq!(reveal_message(&out, "").unwrap(), "Meet at the café 🙂");
        assert_eq!(has_message(&img), None);
        // Each byte changes by at most 1.
        assert!(out.as_raw().iter().zip(img.as_raw()).all(|(a, b)| a.abs_diff(*b) <= 1));

        let locked = hide_message(&img, "secret", "pa55").unwrap();
        assert_eq!(reveal_message(&locked, ""), Err(SecretError::NeedsPassword));
        assert_eq!(reveal_message(&locked, "nope"), Err(SecretError::WrongPassword));
        assert_eq!(reveal_message(&locked, "pa55").unwrap(), "secret");

        let tiny = photo(4, 4);
        assert!(matches!(hide_message(&tiny, "this is far too long", ""), Err(SecretError::TooLong { .. })));
        // Survives a PNG round trip.
        let mut png = Vec::new();
        out.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(reveal_message(&back, "").unwrap(), "Meet at the café 🙂");
    }

    #[test]
    fn recipe_learns_and_roundtrips() {
        let img = photo(90, 60);
        for look in [fun::Look::Warm, fun::Look::BlackWhite, fun::Look::Fade, fun::Look::Pop] {
            let after = look.apply(&img);
            let r = Recipe::learn(&img, &after).unwrap();
            let code = r.to_code();
            assert!(code.len() < 120, "{code}");
            let back = Recipe::from_code(&format!("Try my look: {code} !")).unwrap();
            assert_eq!(back, r);
            let redo = back.apply(&img, 1.0);
            let err: f64 = redo.as_raw().iter().zip(after.as_raw()).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / redo.as_raw().len() as f64;
            assert!(err < 6.0, "{}: average error {err}", look.name());
            assert!(!back.is_identity());
        }
        assert!(Recipe::learn(&img, &img).unwrap().is_identity());
        assert!(Recipe::from_code("RPE1-nonsense").is_none());
        assert_eq!(b64_decode(&b64_encode(b"hello world")).unwrap(), b"hello world");
    }

    #[test]
    fn color_match_moves_towards_reference() {
        let img = photo(80, 80);
        let warm = RgbaImage::from_fn(40, 40, |x, _| Rgba([200 + (x % 40) as u8, 120, 60, 255]));
        let out = color_match(&img, &warm).apply(&img, 1.0);
        let avg = |i: &RgbaImage, c: usize| i.pixels().map(|p| p[c] as f64).sum::<f64>() / (i.width() * i.height()) as f64;
        let dist = |i: &RgbaImage| (0..3).map(|c| (avg(i, c) - avg(&warm, c)).abs()).sum::<f64>();
        assert!(avg(&out, 0) > avg(&img, 0) + 30.0);
        assert!(dist(&out) < dist(&img) * 0.5, "{} vs {}", dist(&out), dist(&img));
        // Matching a photo to itself changes little.
        let same = color_match(&img, &img).apply(&img, 1.0);
        let diff = same.as_raw().iter().zip(img.as_raw()).map(|(a, b)| a.abs_diff(*b) as u32).max().unwrap();
        assert!(diff <= 6, "{diff}");
    }

    #[test]
    fn smart_crop_has_right_shape_and_finds_subject() {
        // A plain picture with a bright, detailed subject on the right.
        let mut img = RgbaImage::from_pixel(300, 200, Rgba([90, 110, 130, 255]));
        for y in 60..140 {
            for x in 220..280 {
                img.put_pixel(x, y, if (x + y) % 6 < 3 { Rgba([250, 40, 40, 255]) } else { Rgba([255, 230, 0, 255]) });
            }
        }
        for s in CROP_SHAPES {
            let a = s.aspect_for(300, 200);
            let r = suggest_crop(&img, a);
            assert!(r.x + r.w <= 300 && r.y + r.h <= 200, "{}", s.name);
            assert!(((r.w as f32 / r.h as f32) - a).abs() < 0.03, "{}: {r:?}", s.name);
        }
        let sq = suggest_crop(&img, 1.0);
        assert!(sq.x + sq.w >= 270, "square crop should keep the subject: {sq:?}");
    }

    #[test]
    fn living_photo_loops_and_encodes() {
        let img = photo(60, 40);
        let mask = GrayImage::from_pixel(60, 40, image::Luma([255]));
        for m in Motion::ALL {
            let frames = living_frames(&img, &mask, m, 1.0, 8);
            assert_eq!(frames.len(), 8);
            assert_ne!(frames[0], frames[4], "{}", m.name());
        }
        let frames = living_frames(&img, &default_motion_mask(&img, Motion::Ripple), Motion::Ripple, 1.0, 4);
        let gif = encode_gif(&frames, 100).unwrap();
        assert_eq!(&gif[..3], b"GIF");
    }
}
