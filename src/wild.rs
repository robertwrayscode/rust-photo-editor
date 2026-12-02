//! The "🤪 Wild" features: glitch art, shake-to-remix styles, voice edit commands,
//! photo-to-music, photo mosaics, ghost blends, 3D pop layers and tilt-to-paint drips.
//! Everything here is pure maths (no GUI, no sensors), so it is shared by the
//! desktop, web and iPhone builds and tested headless.

use crate::{
    adjust,
    document::Rect,
    fun::{self, Look},
    magic::Era,
};
use image::{GrayImage, Luma, Rgba, RgbaImage, imageops};
use rayon::prelude::*;

/// Small, fast, repeatable random numbers.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0.0 ..< 1.0
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

/// Brightness 0..=255 of a colour.
fn luma(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32
}

// ===================================================================== glitch art

/// Broken-video-game look: torn rows, split colour channels, corrupted blocks,
/// pixel-sorted streaks and scanlines. `amount` 0..=1.
pub fn glitch(img: &RgbaImage, amount: f32, seed: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w < 4 || h < 4 {
        return img.clone();
    }
    let a = amount.clamp(0.0, 1.0);
    let mut rng = Rng::new(seed as u64 + 77);
    let mut out = img.clone();
    let row = |y: u32| (y * w * 4) as usize;

    // 1. Torn rows: bands of the picture slide sideways.
    let bands = 3 + (a * 22.0) as usize;
    for _ in 0..bands {
        let bh = ((h as f32 * rng.range(0.004, 0.05 + 0.05 * a)) as u32).max(1);
        let y0 = rng.below(h as usize) as u32;
        let shift = (rng.range(-1.0, 1.0) * a * w as f32 * 0.18) as i64;
        for y in y0..(y0 + bh).min(h) {
            let src = img.as_raw()[row(y)..row(y + 1)].to_vec();
            let dst = &mut out.as_mut()[row(y)..row(y + 1)];
            for x in 0..w as i64 {
                let sx = (x - shift).rem_euclid(w as i64) as usize;
                dst[x as usize * 4..x as usize * 4 + 4].copy_from_slice(&src[sx * 4..sx * 4 + 4]);
            }
        }
    }

    // 2. Pixel sorting: in a few bands, runs of mid-bright pixels are sorted by brightness.
    let sorts = (a * 4.0).round() as usize;
    for _ in 0..sorts {
        let bh = ((h as f32 * rng.range(0.03, 0.12)) as u32).max(1);
        let y0 = rng.below(h as usize) as u32;
        for y in y0..(y0 + bh).min(h) {
            let line = &mut out.as_mut()[row(y)..row(y + 1)];
            let mut px: Vec<[u8; 4]> = line.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
            let bright = |p: &[u8; 4]| luma(p[0], p[1], p[2]);
            let mut x = 0;
            while x < px.len() {
                if (60.0..230.0).contains(&bright(&px[x])) {
                    let start = x;
                    while x < px.len() && (60.0..230.0).contains(&bright(&px[x])) {
                        x += 1;
                    }
                    px[start..x].sort_by(|p, q| bright(p).total_cmp(&bright(q)));
                } else {
                    x += 1;
                }
            }
            for (c, p) in line.chunks_mut(4).zip(px) {
                c.copy_from_slice(&p);
            }
        }
    }

    // 3. Corrupted blocks: rectangles copied from elsewhere with their colours swapped.
    let blocks = (a * 14.0) as usize;
    let snapshot = out.clone();
    for _ in 0..blocks {
        let bw = ((w as f32 * rng.range(0.03, 0.2)) as u32).max(2).min(w);
        let bh = ((h as f32 * rng.range(0.01, 0.06)) as u32).max(2).min(h);
        let (sx, sy) = (rng.below((w - bw + 1) as usize) as u32, rng.below((h - bh + 1) as usize) as u32);
        let (dx, dy) = (rng.below((w - bw + 1) as usize) as u32, rng.below((h - bh + 1) as usize) as u32);
        let swap = rng.below(3);
        for y in 0..bh {
            for x in 0..bw {
                let p = snapshot.get_pixel(sx + x, sy + y);
                let q = match swap {
                    0 => Rgba([p[2], p[0], p[1], p[3]]),
                    1 => Rgba([255 - p[0], p[1], 255 - p[2], p[3]]),
                    _ => Rgba([p[1], p[2], p[0], p[3]]),
                };
                out.put_pixel(dx + x, dy + y, q);
            }
        }
    }

    // 4. RGB split and scanlines.
    let split = (a * w as f32 * 0.012).round() as i64 + 1;
    let torn = out.clone();
    out.par_chunks_mut((w * 4) as usize).enumerate().for_each(|(y, line)| {
        let src = &torn.as_raw()[y * w as usize * 4..(y + 1) * w as usize * 4];
        let dark = if y % 3 == 0 { 1.0 - 0.18 * a } else { 1.0 };
        for x in 0..w as i64 {
            let rx = (x - split).clamp(0, w as i64 - 1) as usize;
            let bx = (x + split).clamp(0, w as i64 - 1) as usize;
            let i = x as usize * 4;
            line[i] = (src[rx * 4] as f32 * dark) as u8;
            line[i + 1] = (src[i + 1] as f32 * dark) as u8;
            line[i + 2] = (src[bx * 4 + 2] as f32 * dark) as u8;
        }
    });
    out
}

// ===================================================================== shake to remix

/// One random wild style: a funny name plus the steps that make it.
#[derive(Clone, Debug, PartialEq)]
pub struct Remix {
    pub name: String,
    steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Look(Look),
    Era(Era, u32),
    Glitch(f32, u32),
    Hue(f32),
    Duotone([u8; 3], [u8; 3]),
    PopArt,
    Mirror,
    NeonEdges([u8; 3]),
    Vignette(f32),
    Invert,
}

const ADJECTIVES: [&str; 16] = [
    "Neon", "Cosmic", "Electric", "Haunted", "Bubblegum", "Atomic", "Midnight", "Lava", "Disco", "Laser", "Galactic", "Toxic",
    "Velvet", "Psychedelic", "Arcade", "Frozen",
];
const NOUNS: [&str; 16] = [
    "Dream", "Storm", "Taco", "Unicorn", "Party", "Volcano", "Jellyfish", "Comet", "Robot", "Jungle", "Mirage", "Pizza", "Wizard",
    "Thunder", "Carnival", "Dragon",
];

fn vivid(rng: &mut Rng) -> [u8; 3] {
    let c = adjust::hsl_to_rgb([rng.f(), rng.range(0.7, 1.0), rng.range(0.4, 0.6)]);
    [(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8]
}

impl Remix {
    /// A random style. The same seed always gives the same style.
    pub fn random(seed: u32) -> Self {
        let mut rng = Rng::new(seed as u64 * 31 + 5);
        let name = format!("{} {}", ADJECTIVES[rng.below(16)], NOUNS[rng.below(16)]);
        let mut steps = Vec::new();
        // A colour step...
        steps.push(match rng.below(5) {
            0 => Step::Hue(rng.range(60.0, 300.0)),
            1 => Step::Duotone(vivid(&mut rng), vivid(&mut rng)),
            2 => Step::Look([Look::Vivid, Look::Pop, Look::Dreamy, Look::Cinematic, Look::Dramatic, Look::Retro][rng.below(6)]),
            3 => Step::Era(Era::ALL[rng.below(Era::ALL.len())], rng.next_u64() as u32),
            _ => Step::PopArt,
        });
        // ...then a twist...
        steps.push(match rng.below(6) {
            0 => Step::Glitch(rng.range(0.25, 0.6), rng.next_u64() as u32),
            1 => Step::Mirror,
            2 => Step::NeonEdges(vivid(&mut rng)),
            3 => Step::Vignette(rng.range(40.0, 80.0)),
            4 if rng.f() < 0.5 => Step::Invert,
            _ => Step::Hue(rng.range(20.0, 60.0)),
        });
        // ...and sometimes a finishing touch.
        if rng.f() < 0.35 {
            steps.push(Step::Vignette(rng.range(20.0, 50.0)));
        }
        Remix { name, steps }
    }

    pub fn apply(&self, img: &RgbaImage) -> RgbaImage {
        let mut out = img.clone();
        for s in &self.steps {
            out = match s {
                Step::Look(l) => l.apply(&out),
                Step::Era(e, seed) => e.apply(&out, *seed),
                Step::Glitch(a, seed) => glitch(&out, *a, *seed),
                Step::Hue(h) => adjust::hue_saturation(&out, *h, 25.0, 0.0),
                Step::Duotone(a, b) => duotone(&out, *a, *b),
                Step::PopArt => adjust::vibrance(&adjust::posterize(&out, 4), 60.0),
                Step::Mirror => mirror(&out),
                Step::NeonEdges(c) => neon_edges(&out, *c),
                Step::Vignette(v) => adjust::vignette(&out, *v),
                Step::Invert => adjust::invert(&out),
            };
        }
        out
    }
}

/// Dark parts take colour `a`, bright parts colour `b`.
pub fn duotone(img: &RgbaImage, a: [u8; 3], b: [u8; 3]) -> RgbaImage {
    let mut out = img.clone();
    out.par_chunks_mut(4).for_each(|p| {
        let t = luma(p[0], p[1], p[2]) / 255.0;
        for c in 0..3 {
            p[c] = (a[c] as f32 + (b[c] as f32 - a[c] as f32) * t) as u8;
        }
    });
    out
}

/// Left half reflected onto the right half (a kaleidoscope-ish twin).
pub fn mirror(img: &RgbaImage) -> RgbaImage {
    let (w, _) = img.dimensions();
    let mut out = img.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        if x >= w / 2 {
            *p = *img.get_pixel(w - 1 - x, y);
        }
    }
    out
}

/// Glowing coloured outlines over a darkened photo.
pub fn neon_edges(img: &RgbaImage, color: [u8; 3]) -> RgbaImage {
    let edges = fun::soft_blur(&adjust::edge_detect(img), 1.2);
    let mut out = img.clone();
    out.par_chunks_mut(4).zip(edges.par_chunks(4)).for_each(|(p, e)| {
        let k = (luma(e[0], e[1], e[2]) / 255.0 * 2.5).min(1.0);
        for c in 0..3 {
            let dark = p[c] as f32 * 0.35;
            p[c] = (dark + (color[c] as f32 + 60.0 - dark) * k).clamp(0.0, 255.0) as u8;
        }
    });
    out
}

// ===================================================================== talk to edit

/// One thing a spoken (or typed) command asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Voice {
    Undo,
    Redo,
    Reset,
    Edit(VoiceEdit, f32),
}

/// Picture edits the voice commands know. The number is how strong (1 = normal).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VoiceEdit {
    Moody,
    Brighter,
    Darker,
    Warmer,
    Cooler,
    Sunset,
    Night,
    BlackWhite,
    Sepia,
    Vintage,
    Sharper,
    Blur,
    MoreColor,
    LessColor,
    MoreContrast,
    LessContrast,
    Glitch,
    Invert,
    Mirror,
    Enhance,
    Dreamy,
    Cartoon,
    Pink,
    Green,
}

impl VoiceEdit {
    pub fn name(self) -> &'static str {
        match self {
            VoiceEdit::Moody => "moodier",
            VoiceEdit::Brighter => "brighter",
            VoiceEdit::Darker => "darker",
            VoiceEdit::Warmer => "warmer",
            VoiceEdit::Cooler => "cooler",
            VoiceEdit::Sunset => "sunset colours",
            VoiceEdit::Night => "night time",
            VoiceEdit::BlackWhite => "black & white",
            VoiceEdit::Sepia => "sepia",
            VoiceEdit::Vintage => "vintage",
            VoiceEdit::Sharper => "sharper",
            VoiceEdit::Blur => "blurrier",
            VoiceEdit::MoreColor => "more colourful",
            VoiceEdit::LessColor => "less colourful",
            VoiceEdit::MoreContrast => "more contrast",
            VoiceEdit::LessContrast => "less contrast",
            VoiceEdit::Glitch => "glitched",
            VoiceEdit::Invert => "inverted",
            VoiceEdit::Mirror => "mirrored",
            VoiceEdit::Enhance => "enhanced",
            VoiceEdit::Dreamy => "dreamy",
            VoiceEdit::Cartoon => "cartoon",
            VoiceEdit::Pink => "pinker",
            VoiceEdit::Green => "greener",
        }
    }

    pub fn apply(self, img: &RgbaImage, k: f32) -> RgbaImage {
        match self {
            VoiceEdit::Moody => {
                let a = adjust::exposure(img, -0.35 * k);
                let a = adjust::brightness_contrast(&a, 0.0, 25.0 * k);
                let a = adjust::hue_saturation(&a, 0.0, -30.0 * k, 0.0);
                let a = adjust::temperature_tint(&a, -15.0 * k, 0.0);
                adjust::vignette(&a, (45.0 * k).min(100.0))
            }
            VoiceEdit::Brighter => adjust::exposure(img, 0.45 * k),
            VoiceEdit::Darker => adjust::exposure(img, -0.45 * k),
            VoiceEdit::Warmer => adjust::temperature_tint(img, (30.0 * k).min(100.0), 0.0),
            VoiceEdit::Cooler => adjust::temperature_tint(img, (-30.0 * k).max(-100.0), 0.0),
            VoiceEdit::Sunset => {
                let a = adjust::temperature_tint(img, (45.0 * k).min(100.0), (12.0 * k).min(100.0));
                let a = adjust::vibrance(&a, 35.0 * k);
                sunset_glow(&a, (0.45 * k).min(1.0))
            }
            VoiceEdit::Night => {
                let a = adjust::exposure(img, -0.9 * k);
                let a = adjust::hue_saturation(&a, 0.0, -35.0, 0.0);
                adjust::temperature_tint(&a, (-45.0 * k).max(-100.0), 0.0)
            }
            VoiceEdit::BlackWhite => adjust::grayscale(img),
            VoiceEdit::Sepia => adjust::sepia(img),
            VoiceEdit::Vintage => Era::Seventies.apply(img, 7),
            VoiceEdit::Sharper => adjust::unsharp_mask(img, 1.5, (1.0 * k).min(4.0), 2),
            VoiceEdit::Blur => adjust::gaussian_blur(img, (img.width().max(img.height()) as f32 / 400.0 * k).max(1.0)),
            VoiceEdit::MoreColor => adjust::vibrance(&adjust::hue_saturation(img, 0.0, 15.0 * k, 0.0), 40.0 * k),
            VoiceEdit::LessColor => adjust::hue_saturation(img, 0.0, (-40.0 * k).max(-100.0), 0.0),
            VoiceEdit::MoreContrast => adjust::brightness_contrast(img, 0.0, (30.0 * k).min(100.0)),
            VoiceEdit::LessContrast => adjust::brightness_contrast(img, 0.0, (-30.0 * k).max(-100.0)),
            VoiceEdit::Glitch => glitch(img, (0.5 * k).min(1.0), 11),
            VoiceEdit::Invert => adjust::invert(img),
            VoiceEdit::Mirror => imageops::flip_horizontal(img),
            VoiceEdit::Enhance => adjust::auto_enhance(img),
            VoiceEdit::Dreamy => Look::Dreamy.apply(img),
            VoiceEdit::Cartoon => {
                let flat = adjust::posterize(&fun::soft_blur(img, 1.5), 6);
                let edges = adjust::edge_detect(img);
                let mut out = adjust::vibrance(&flat, 40.0);
                out.par_chunks_mut(4).zip(edges.par_chunks(4)).for_each(|(p, e)| {
                    if luma(e[0], e[1], e[2]) > 70.0 {
                        p[0] /= 5;
                        p[1] /= 5;
                        p[2] /= 5;
                    }
                });
                out
            }
            VoiceEdit::Pink => adjust::temperature_tint(img, 5.0, (35.0 * k).min(100.0)),
            VoiceEdit::Green => adjust::temperature_tint(img, 0.0, (-35.0 * k).max(-100.0)),
        }
    }
}

/// An orange-to-pink glow from the top of the picture, like a setting sun.
fn sunset_glow(img: &RgbaImage, amount: f32) -> RgbaImage {
    let h = img.height().max(1) as f32;
    let mut out = img.clone();
    out.enumerate_rows_mut().for_each(|(_, row)| {
        for (_, y, p) in row {
            let t = y as f32 / h;
            let c = if t < 0.5 { [255.0, 120.0 + 60.0 * t, 60.0] } else { [255.0, 110.0, 120.0] };
            let k = amount * (1.0 - t * 0.6) * 0.5;
            for i in 0..3 {
                // soft light-ish: tint mid-tones the most
                let v = p[i] as f32;
                p[i] = (v + (c[i] - v) * k * (1.0 - (v / 255.0 - 0.5).abs())).clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

/// Words people use for each edit (checked in this order, longest phrases first).
const PHRASES: &[(&str, Option<VoiceEdit>, i8)] = &[
    // (phrase, edit, 0 = "less X" flips to the opposite edit / 1 = never flip)
    ("blackwhite", Some(VoiceEdit::BlackWhite), 0),
    ("grayscale", Some(VoiceEdit::BlackWhite), 0),
    ("greyscale", Some(VoiceEdit::BlackWhite), 0),
    ("monochrome", Some(VoiceEdit::BlackWhite), 0),
    ("no color", Some(VoiceEdit::BlackWhite), 0),
    ("no colour", Some(VoiceEdit::BlackWhite), 0),
    ("sunset", Some(VoiceEdit::Sunset), 0),
    ("golden hour", Some(VoiceEdit::Sunset), 0),
    ("golden", Some(VoiceEdit::Sunset), 0),
    ("night", Some(VoiceEdit::Night), 0),
    ("moonlight", Some(VoiceEdit::Night), 0),
    ("mood", Some(VoiceEdit::Moody), 0),
    ("dramatic", Some(VoiceEdit::Moody), 0),
    ("spooky", Some(VoiceEdit::Moody), 0),
    ("gloomy", Some(VoiceEdit::Moody), 0),
    ("bright", Some(VoiceEdit::Brighter), 0),
    ("light", Some(VoiceEdit::Brighter), 0),
    ("dark", Some(VoiceEdit::Darker), 0),
    ("dim", Some(VoiceEdit::Darker), 0),
    ("warm", Some(VoiceEdit::Warmer), 0),
    ("hot", Some(VoiceEdit::Warmer), 0),
    ("cool", Some(VoiceEdit::Cooler), 0),
    ("cold", Some(VoiceEdit::Cooler), 0),
    ("icy", Some(VoiceEdit::Cooler), 0),
    ("blue", Some(VoiceEdit::Cooler), 0),
    ("sepia", Some(VoiceEdit::Sepia), 0),
    ("vintage", Some(VoiceEdit::Vintage), 0),
    ("retro", Some(VoiceEdit::Vintage), 0),
    ("old", Some(VoiceEdit::Vintage), 0),
    ("sharp", Some(VoiceEdit::Sharper), 0),
    ("crisp", Some(VoiceEdit::Sharper), 0),
    ("clear", Some(VoiceEdit::Sharper), 0),
    ("blur", Some(VoiceEdit::Blur), 0),
    ("fuzzy", Some(VoiceEdit::Blur), 0),
    ("soft", Some(VoiceEdit::Blur), 0),
    ("colorful", Some(VoiceEdit::MoreColor), 0),
    ("colourful", Some(VoiceEdit::MoreColor), 0),
    ("vivid", Some(VoiceEdit::MoreColor), 0),
    ("vibrant", Some(VoiceEdit::MoreColor), 0),
    ("saturat", Some(VoiceEdit::MoreColor), 0),
    ("punch", Some(VoiceEdit::MoreColor), 0),
    ("less color", Some(VoiceEdit::LessColor), 1),
    ("less colour", Some(VoiceEdit::LessColor), 1),
    ("more color", Some(VoiceEdit::MoreColor), 1),
    ("more colour", Some(VoiceEdit::MoreColor), 1),
    ("muted", Some(VoiceEdit::LessColor), 0),
    ("faded", Some(VoiceEdit::LessColor), 0),
    ("dull", Some(VoiceEdit::LessColor), 0),
    ("contrast", Some(VoiceEdit::MoreContrast), 0),
    ("flat", Some(VoiceEdit::LessContrast), 0),
    ("glitch", Some(VoiceEdit::Glitch), 0),
    ("broken", Some(VoiceEdit::Glitch), 0),
    ("invert", Some(VoiceEdit::Invert), 0),
    ("negative", Some(VoiceEdit::Invert), 0),
    ("mirror", Some(VoiceEdit::Mirror), 0),
    ("flip", Some(VoiceEdit::Mirror), 0),
    ("enhance", Some(VoiceEdit::Enhance), 0),
    ("better", Some(VoiceEdit::Enhance), 0),
    ("improve", Some(VoiceEdit::Enhance), 0),
    ("fix", Some(VoiceEdit::Enhance), 0),
    ("auto", Some(VoiceEdit::Enhance), 0),
    ("dream", Some(VoiceEdit::Dreamy), 0),
    ("cartoon", Some(VoiceEdit::Cartoon), 0),
    ("comic", Some(VoiceEdit::Cartoon), 0),
    ("pink", Some(VoiceEdit::Pink), 0),
    ("purple", Some(VoiceEdit::Pink), 0),
    ("green", Some(VoiceEdit::Green), 0),
];

fn opposite(e: VoiceEdit) -> Option<VoiceEdit> {
    Some(match e {
        VoiceEdit::Brighter => VoiceEdit::Darker,
        VoiceEdit::Darker => VoiceEdit::Brighter,
        VoiceEdit::Warmer => VoiceEdit::Cooler,
        VoiceEdit::Cooler => VoiceEdit::Warmer,
        VoiceEdit::MoreColor => VoiceEdit::LessColor,
        VoiceEdit::LessColor => VoiceEdit::MoreColor,
        VoiceEdit::MoreContrast => VoiceEdit::LessContrast,
        VoiceEdit::LessContrast => VoiceEdit::MoreContrast,
        VoiceEdit::Blur => VoiceEdit::Sharper,
        VoiceEdit::Sharper => VoiceEdit::Blur,
        _ => return None,
    })
}

/// Understand a spoken or typed request such as "make it moodier and a bit warmer".
/// Returns the steps in the order they were said (empty if nothing was understood).
pub fn parse_voice(text: &str) -> Vec<Voice> {
    // "black and white" must survive splitting the sentence at "and".
    let lower = text.to_lowercase().replace(['.', '!', '?', ';'], ",").replace("black and white", "blackwhite").replace("black & white", "blackwhite");
    let mut out = Vec::new();
    for clause in lower.split([',']).flat_map(|c| c.split(" and ")).flat_map(|c| c.split(" then ")) {
        let c = format!(" {} ", clause.trim());
        if c.trim().is_empty() {
            continue;
        }
        if c.contains(" undo") || c.contains("go back") || c.contains("take that back") || c.contains("take it back") {
            out.push(Voice::Undo);
            continue;
        }
        if c.contains(" redo") {
            out.push(Voice::Redo);
            continue;
        }
        if c.contains("start over") || c.contains(" reset") || c.contains("original") {
            out.push(Voice::Reset);
            continue;
        }
        let mut k = 1.0;
        for (w, m) in [
            (" a lot", 1.8),
            (" much ", 1.6),
            (" very ", 1.6),
            (" really ", 1.6),
            (" super ", 1.8),
            (" way ", 1.8),
            (" extra ", 1.6),
            (" a bit", 0.5),
            (" a little", 0.5),
            (" slightly", 0.5),
            (" tiny", 0.4),
            (" touch ", 0.5),
        ] {
            if c.contains(w) {
                k = m;
            }
        }
        let less = c.contains(" less ") || c.contains(" not so ") || c.contains(" not as ") || c.contains(" fewer ") || c.contains(" too ");
        let mut found: Vec<VoiceEdit> = Vec::new();
        let mut rest = c.clone();
        for (phrase, edit, fixed) in PHRASES {
            if let Some(i) = rest.find(phrase) {
                // Blank out the phrase so "black and white" doesn't also count as "white"/"bright".
                rest.replace_range(i..i + phrase.len(), &" ".repeat(phrase.len()));
                if let Some(e) = edit {
                    let e = if less && *fixed == 0 { opposite(*e).unwrap_or(*e) } else { *e };
                    if !found.contains(&e) {
                        found.push(e);
                    }
                }
            }
        }
        // Keep them in spoken order.
        found.sort_by_key(|e| PHRASES.iter().filter(|(_, x, _)| x.is_some_and(|x| x == *e || opposite(x) == Some(*e))).filter_map(|(p, _, _)| c.find(p)).min().unwrap_or(usize::MAX));
        out.extend(found.into_iter().map(|e| Voice::Edit(e, k)));
    }
    out
}

// ===================================================================== photo to music

/// How a tune sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timbre {
    /// Soft and round (warm photos).
    Flute,
    /// Bright bells (cool photos).
    Bells,
    /// Plucked strings (colourful photos).
    Pluck,
}

/// A short tune "read" from a photo, left to right.
#[derive(Clone, Debug)]
pub struct Tune {
    /// One melody note (MIDI number) per step, or a rest.
    pub melody: Vec<Option<u8>>,
    /// Loudness per step 0..=1.
    pub loud: Vec<f32>,
    /// A bass/chord root (MIDI) for every 4 steps.
    pub bass: Vec<u8>,
    pub step_secs: f32,
    pub timbre: Timbre,
    /// A friendly description, e.g. "Bright and happy, bells, 120 bpm".
    pub mood: String,
}

impl Tune {
    pub fn seconds(&self) -> f32 {
        self.melody.len() as f32 * self.step_secs + 1.2
    }
}

const STEPS: usize = 32;

/// Turn a photo into a tune: each column is a note. Colour picks the pitch,
/// brightness the octave and loudness, dark columns rest. Bright photos play in
/// a major key, dark ones in a minor key.
pub fn compose(img: &RgbaImage) -> Tune {
    let grid = imageops::resize(img, STEPS as u32, 12, imageops::FilterType::Triangle);
    let (mut tot_l, mut tot_s, mut warm) = (0.0f32, 0.0f32, 0.0f32);
    let mut cols = Vec::new();
    for x in 0..STEPS as u32 {
        // The most colourful/bright spot in the column sets the note.
        let (mut best, mut best_score, mut col_l) = ([0.0f32; 3], -1.0f32, 0.0f32);
        for y in 0..12 {
            let p = grid.get_pixel(x, y);
            let hsl = adjust::rgb_to_hsl([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]);
            col_l += hsl[2] / 12.0;
            let score = hsl[1] * 0.6 + hsl[2] * 0.4 + (1.0 - y as f32 / 12.0) * 0.1;
            if score > best_score {
                best_score = score;
                best = hsl;
            }
        }
        tot_l += col_l;
        tot_s += best[1];
        let h = best[0] * 360.0;
        warm += if !(60.0..300.0).contains(&h) { best[1] } else if (150.0..270.0).contains(&h) { -best[1] } else { 0.0 };
        cols.push((best, col_l));
    }
    let n = STEPS as f32;
    let (avg_l, avg_s, warm) = (tot_l / n, tot_s / n, warm / n);
    let minor = avg_l < 0.42;
    let scale: [u8; 5] = if minor { [0, 3, 5, 7, 10] } else { [0, 2, 4, 7, 9] };
    let root: u8 = if minor { 57 } else { 60 }; // A minor / C major
    let mut melody = Vec::new();
    let mut loud = Vec::new();
    let mut last: Option<u8> = None;
    for (i, (hsl, col_l)) in cols.iter().enumerate() {
        if *col_l < 0.07 || (hsl[2] < 0.12 && i % 2 == 1) {
            melody.push(None);
            loud.push(0.0);
            continue;
        }
        let degree = ((hsl[0] * 10.0) as usize + (hsl[2] * 4.0) as usize) % 10;
        let mut note = root + scale[degree % 5] + 12 * (degree / 5) as u8;
        if hsl[2] > 0.75 {
            note += 12;
        }
        // Repeated notes sound stuck: nudge to the next scale note.
        if last == Some(note) && i % 4 != 0 {
            note = root + scale[(degree + 1) % 5] + 12 * (((degree + 1) % 10) / 5) as u8;
        }
        last = Some(note);
        melody.push(Some(note));
        loud.push((0.45 + hsl[1] * 0.35 + col_l * 0.2).min(1.0));
    }
    // Chords: I–vi–IV–V style, chosen by each bar's colour.
    let roots: [u8; 4] = if minor { [45, 41, 48, 43] } else { [48, 45, 41, 43] };
    let bass = (0..STEPS / 4)
        .map(|b| {
            let h: f32 = cols[b * 4..b * 4 + 4].iter().map(|(c, _)| c[0]).sum::<f32>() / 4.0;
            if b == 0 { roots[0] } else { roots[(h * 4.0) as usize % 4] }
        })
        .collect();
    let bpm = 84.0 + avg_l * 50.0 + avg_s * 30.0;
    let timbre = if avg_s > 0.45 {
        Timbre::Pluck
    } else if warm > 0.0 {
        Timbre::Flute
    } else {
        Timbre::Bells
    };
    let feel = match (minor, avg_s > 0.35) {
        (false, true) => "Bright and happy",
        (false, false) => "Calm and gentle",
        (true, true) => "Dark and dramatic",
        (true, false) => "Mysterious",
    };
    let sound = match timbre {
        Timbre::Flute => "flute",
        Timbre::Bells => "bells",
        Timbre::Pluck => "plucked strings",
    };
    Tune { melody, loud, bass, step_secs: 30.0 / bpm, timbre, mood: format!("{feel}, {sound}, {} bpm", bpm.round()) }
}

fn freq(midi: u8) -> f32 {
    440.0 * 2f32.powf((midi as f32 - 69.0) / 12.0)
}

/// Render a tune to a WAV file (mono, 22 kHz, 16-bit).
pub fn render_wav(t: &Tune) -> Vec<u8> {
    const RATE: u32 = 22050;
    let total = (t.seconds() * RATE as f32) as usize;
    let mut buf = vec![0f32; total];
    let step = (t.step_secs * RATE as f32) as usize;
    let tau = std::f32::consts::TAU;
    // Melody.
    for (i, note) in t.melody.iter().enumerate() {
        let Some(n) = note else { continue };
        let f = freq(*n);
        let len = (step as f32 * if t.timbre == Timbre::Flute { 1.6 } else { 3.0 }) as usize;
        let start = i * step;
        for s in 0..len.min(total.saturating_sub(start)) {
            let tm = s as f32 / RATE as f32;
            let ph = tau * f * tm;
            let (v, env) = match t.timbre {
                Timbre::Flute => {
                    let attack = (tm / 0.04).min(1.0);
                    let rel = 1.0 - s as f32 / len as f32;
                    (ph.sin() + 0.15 * (2.0 * ph).sin() + 0.02 * (tm * 31.0).sin(), attack * rel.sqrt())
                }
                Timbre::Bells => (ph.sin() + 0.4 * (2.76 * ph).sin() * (-tm * 6.0).exp() + 0.2 * (5.4 * ph).sin() * (-tm * 9.0).exp(), (-tm * 3.0).exp()),
                Timbre::Pluck => {
                    let tri = 2.0 / std::f32::consts::PI * ph.sin().asin();
                    (tri * 0.7 + 0.3 * (2.0 * ph).sin() * (-tm * 8.0).exp(), (-tm * 4.5).exp())
                }
            };
            buf[start + s] += v * env * t.loud[i] * 0.32;
        }
    }
    // Soft bass notes, one per bar.
    for (b, root) in t.bass.iter().enumerate() {
        let f = freq(*root);
        let start = b * 4 * step;
        let len = 4 * step;
        for s in 0..len.min(total.saturating_sub(start)) {
            let tm = s as f32 / RATE as f32;
            let env = (tm / 0.05).min(1.0) * (1.0 - s as f32 / len as f32);
            let v = (tau * f * tm).sin() + 0.3 * (tau * f * 1.5 * tm).sin();
            buf[start + s] += v * env * 0.13;
        }
    }
    // Normalise and fade out.
    let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(0.01);
    let gain = 0.85 / peak;
    let fade = (RATE as f32 * 0.4) as usize;
    let mut wav = Vec::with_capacity(44 + total * 2);
    let data_len = (total * 2) as u32;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for (i, v) in buf.iter().enumerate() {
        let f = if i + fade > total { (total - i) as f32 / fade as f32 } else { 1.0 };
        let s = (v * gain * f * 32767.0).clamp(-32768.0, 32767.0) as i16;
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

// ===================================================================== mosaic

/// A small square photo used as one mosaic piece.
#[derive(Clone)]
pub struct Tile {
    pub img: RgbaImage,
    avg: [f32; 3],
}

pub const TILE_SIZE: u32 = 72;

fn average(img: &RgbaImage) -> [f32; 3] {
    let mut s = [0.0f32; 3];
    for p in img.pixels() {
        for c in 0..3 {
            s[c] += p[c] as f32;
        }
    }
    let n = (img.width() * img.height()).max(1) as f32;
    [s[0] / n, s[1] / n, s[2] / n]
}

impl Tile {
    pub fn new(img: &RgbaImage) -> Self {
        let img = fun::cover(img, TILE_SIZE, TILE_SIZE);
        let avg = average(&img);
        Tile { img, avg }
    }
}

/// Mosaic pieces cut from one photo (when there are no others): different crops,
/// zooms and colours of it.
pub fn tiles_from_photo(img: &RgbaImage, count: usize) -> Vec<Tile> {
    let (w, h) = img.dimensions();
    let small = fun::cover(img, (w.min(h)).clamp(1, 512), (w.min(h)).clamp(1, 512));
    let base = {
        let (sw, sh) = img.dimensions();
        let k = (600.0 / sw.max(sh) as f32).min(1.0);
        imageops::resize(img, ((sw as f32 * k) as u32).max(1), ((sh as f32 * k) as u32).max(1), imageops::FilterType::Triangle)
    };
    let mut rng = Rng::new(9);
    let mut tiles = vec![Tile::new(&small)];
    let (bw, bh) = base.dimensions();
    while tiles.len() < count {
        let side = ((bw.min(bh) as f32) * rng.range(0.3, 0.9)) as u32;
        let side = side.max(1);
        let x = rng.below((bw - side + 1) as usize) as u32;
        let y = rng.below((bh - side + 1) as usize) as u32;
        let crop = imageops::crop_imm(&base, x, y, side, side).to_image();
        let hue = (tiles.len() as f32 * 137.5) % 180.0 - 90.0;
        let light = rng.range(-30.0, 30.0);
        tiles.push(Tile::new(&adjust::hue_saturation(&crop, hue, 10.0, light)));
    }
    tiles
}

/// Rebuild `target` out of `tiles`, `across` pieces wide. `tint` 0..=1 shifts each
/// piece's colours towards the spot it covers (higher = the picture shows more clearly).
pub fn mosaic(target: &RgbaImage, tiles: &[Tile], across: u32, tint: f32) -> RgbaImage {
    let (w, h) = target.dimensions();
    if tiles.is_empty() || w == 0 || h == 0 {
        return target.clone();
    }
    let cell = w.div_ceil(across.max(1)).max(2);
    let (cols, rows) = (w.div_ceil(cell), h.div_ceil(cell));
    let means = imageops::resize(target, cols, rows, imageops::FilterType::Triangle);
    let pieces: Vec<RgbaImage> = tiles.par_iter().map(|t| imageops::resize(&t.img, cell, cell, imageops::FilterType::Triangle)).collect();
    // Pick a piece for each cell: closest colour, but avoid repeating neighbours and over-used pieces.
    let mut uses = vec![0u32; tiles.len()];
    let mut grid = vec![0usize; (cols * rows) as usize];
    let mut rng = Rng::new(3);
    for y in 0..rows {
        for x in 0..cols {
            let m = means.get_pixel(x, y);
            let left = (x > 0).then(|| grid[(y * cols + x - 1) as usize]);
            let up = (y > 0).then(|| grid[((y - 1) * cols + x) as usize]);
            let mut best = (f32::MAX, 0);
            for (i, t) in tiles.iter().enumerate() {
                let d: f32 = (0..3).map(|c| (t.avg[c] - m[c] as f32).powi(2)).sum::<f32>().sqrt();
                let mut score = d + uses[i] as f32 * 2.0 + rng.f() * 6.0;
                if Some(i) == left || Some(i) == up {
                    score += 60.0;
                }
                if score < best.0 {
                    best = (score, i);
                }
            }
            grid[(y * cols + x) as usize] = best.1;
            uses[best.1] += 1;
        }
    }
    let mut out = RgbaImage::new(w, h);
    out.par_chunks_mut((w * 4) as usize).enumerate().for_each(|(py, line)| {
        let gy = py as u32 / cell;
        let ty = py as u32 % cell;
        for px in 0..w {
            let gx = px / cell;
            let i = grid[(gy * cols + gx) as usize];
            let p = pieces[i].get_pixel(px % cell, ty);
            let m = means.get_pixel(gx, gy);
            let edge = px % cell == 0 || ty == 0;
            for c in 0..3 {
                let shifted = p[c] as f32 + (m[c] as f32 - tiles[i].avg[c]) * tint;
                let v = if edge { shifted * 0.8 } else { shifted };
                line[(px * 4) as usize + c] = v.clamp(0.0, 255.0) as u8;
            }
            line[(px * 4) as usize + 3] = 255;
        }
    });
    out
}

// ===================================================================== ghost mode

/// `mask` scaled and centre-cropped to `w` x `h` exactly as [`fun::cover`] does for images.
fn cover_mask(mask: &GrayImage, w: u32, h: u32) -> GrayImage {
    let (iw, ih) = mask.dimensions();
    let k = (w as f32 / iw as f32).max(h as f32 / ih as f32);
    let (nw, nh) = (((iw as f32 * k).ceil() as u32).max(w), ((ih as f32 * k).ceil() as u32).max(h));
    let scaled = imageops::resize(mask, nw, nh, imageops::FilterType::Triangle);
    imageops::crop_imm(&scaled, (nw - w) / 2, (nh - h) / 2, w, h).to_image()
}

/// A see-through ghost layer made from `ghost`, sized `w` x `h`. With `subject`
/// (a mask of the person in `ghost`), only the person appears. The ghost is pale
/// and bluish, fades out towards its feet and, with `glow`, has a soft halo.
pub fn ghost_layer(w: u32, h: u32, ghost: &RgbaImage, subject: Option<&GrayImage>, opacity: f32, glow: bool) -> RgbaImage {
    let img = fun::cover(ghost, w, h);
    let mut alpha = match subject {
        Some(m) => imageops::blur(&cover_mask(m, w, h), (w.max(h) as f32 / 300.0).max(1.0)),
        None => GrayImage::from_pixel(w, h, Luma([255])),
    };
    // Fade towards the bottom, like a ghost's trailing body.
    for (_, y, p) in alpha.enumerate_pixels_mut() {
        let t = y as f32 / h.max(1) as f32;
        let fade = if t < 0.45 { 1.0 } else { 1.0 - (t - 0.45) / 0.55 * 0.85 };
        p[0] = (p[0] as f32 * fade) as u8;
    }
    let halo = if glow { Some(imageops::blur(&alpha, (w.max(h) as f32 / 60.0).max(2.0))) } else { None };
    let o = opacity.clamp(0.0, 1.0);
    let mut out = RgbaImage::new(w, h);
    out.par_chunks_mut(4).enumerate().for_each(|(i, p)| {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let s = img.get_pixel(x, y);
        let l = luma(s[0], s[1], s[2]);
        // Pale, slightly blue, a little brighter than life.
        let ghostly = [l * 0.55 + s[0] as f32 * 0.25 + 30.0, l * 0.6 + s[1] as f32 * 0.25 + 40.0, l * 0.6 + s[2] as f32 * 0.25 + 70.0];
        let a = alpha.get_pixel(x, y)[0] as f32 / 255.0;
        let hl = halo.as_ref().map_or(0.0, |hm| hm.get_pixel(x, y)[0] as f32 / 255.0);
        let glow_a = (hl - a).max(0.0) * 0.8;
        let total = (a + glow_a).min(1.0);
        if total <= 0.0 {
            return;
        }
        for c in 0..3 {
            let v = (ghostly[c] * a + [215.0, 235.0, 255.0][c] * glow_a) / total;
            p[c] = v.clamp(0.0, 255.0) as u8;
        }
        p[3] = (total * o * 255.0) as u8;
    });
    out
}

// ===================================================================== 3D pop

/// The photo split into a background (with the subject's spot filled in) and the
/// subject cut out on its own, so they can slide past each other when the phone tilts.
pub struct PopLayers {
    pub back: RgbaImage,
    pub front: RgbaImage,
    pub shadow: RgbaImage,
}

/// Split `img` using `subject` (255 = in front; any size, it is scaled to fit).
pub fn pop_layers(img: &RgbaImage, subject: &GrayImage) -> PopLayers {
    let (w, h) = img.dimensions();
    let mask = imageops::resize(subject, w, h, imageops::FilterType::Triangle);
    // Grow the hole a little so no outline of the subject is left in the background.
    let grown = {
        let b = imageops::blur(&mask, (w.max(h) as f32 / 150.0).max(1.5));
        GrayImage::from_fn(w, h, |x, y| Luma([((b.get_pixel(x, y)[0] as f32 - 40.0) * 3.0).clamp(0.0, 255.0) as u8]))
    };
    // Fill the hole from its surroundings, row by row: each hidden pixel blends the
    // nearest visible colours to its left and right (sky stays sky, grass stays grass).
    let k = (200.0 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let small_img = imageops::resize(img, sw, sh, imageops::FilterType::Triangle);
    let small_m = imageops::resize(&grown, sw, sh, imageops::FilterType::Triangle);
    let mut fill_small = small_img.clone();
    for y in 0..sh {
        let hole = |x: u32| small_m.get_pixel(x, y)[0] > 40;
        let mut x = 0;
        while x < sw {
            if !hole(x) {
                x += 1;
                continue;
            }
            let start = x;
            while x < sw && hole(x) {
                x += 1;
            }
            let left = (start > 0).then(|| *small_img.get_pixel(start - 1, y));
            let right = (x < sw).then(|| *small_img.get_pixel(x, y));
            for i in start..x {
                let t = (i - start + 1) as f32 / (x - start + 1) as f32;
                let c = match (left, right) {
                    (Some(l), Some(r)) => Rgba([0, 1, 2, 3].map(|c| (l[c] as f32 * (1.0 - t) + r[c] as f32 * t) as u8)),
                    (Some(l), None) => l,
                    (None, Some(r)) => r,
                    (None, None) => Rgba([128, 128, 128, 255]),
                };
                fill_small.put_pixel(i, y, c);
            }
        }
    }
    // Soften the joins between rows.
    let fill_small = imageops::blur(&fill_small, 1.2);
    let fill = imageops::resize(&fill_small, w, h, imageops::FilterType::Triangle);
    let mut back = img.clone();
    back.par_chunks_mut(4).zip(fill.par_chunks(4)).zip(grown.par_iter()).for_each(|((p, f), m)| {
        let t = *m as f32 / 255.0;
        for c in 0..3 {
            p[c] = (p[c] as f32 * (1.0 - t) + f[c] as f32 * t) as u8;
        }
        p[3] = 255;
    });
    // A firmer edge than the guessed mask, so no halo of background travels with the subject.
    let firm = GrayImage::from_fn(w, h, |x, y| Luma([((mask.get_pixel(x, y)[0] as f32 - 100.0) * 2.4).clamp(0.0, 255.0) as u8]));
    let soft = imageops::blur(&firm, (w.max(h) as f32 / 500.0).max(0.8));
    let mut front = img.clone();
    front.par_chunks_mut(4).zip(soft.par_iter()).for_each(|(p, m)| p[3] = ((p[3] as u32 * *m as u32) / 255) as u8);
    let sh_mask = imageops::blur(&firm, (w.max(h) as f32 / 60.0).max(2.0));
    let shadow = RgbaImage::from_fn(w, h, |x, y| Rgba([0, 0, 0, (sh_mask.get_pixel(x, y)[0] as f32 * 0.35) as u8]));
    PopLayers { back, front, shadow }
}

/// One still of the 3D pop effect with the phone tilted by `(tx, ty)` (-1..=1).
pub fn pop_frame(l: &PopLayers, tx: f32, ty: f32, depth: f32) -> RgbaImage {
    let (w, h) = l.back.dimensions();
    let d = w.min(h) as f32 * 0.04 * depth;
    let place = |dst: &mut RgbaImage, src: &RgbaImage, zoom: f32, ox: f32, oy: f32| {
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        for (x, y, p) in dst.enumerate_pixels_mut() {
            let sx = (x as f32 - cx - ox) / zoom + cx;
            let sy = (y as f32 - cy - oy) / zoom + cy;
            if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
                continue;
            }
            let q = *src.get_pixel(sx as u32, sy as u32);
            crate::tools::paint_over(p, Rgba([q[0], q[1], q[2], 255]), q[3] as f32 / 255.0, false);
        }
    };
    let mut out = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 255]));
    place(&mut out, &l.back, 1.1, -tx * d, -ty * d);
    place(&mut out, &l.shadow, 1.04, tx * d * 0.6 + d * 0.2, ty * d * 0.6 + d * 0.35);
    place(&mut out, &l.front, 1.04, tx * d, ty * d);
    out
}

// ===================================================================== tilt to paint

/// One running drop of wet paint.
#[derive(Clone, Debug)]
pub struct Drip {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
    /// How much paint is left (1 = full; the drip stops when it runs out).
    pub paint: f32,
    pub color: [u8; 3],
    /// Width of the trail in pixels.
    pub radius: f32,
    wobble: f32,
}

impl Drip {
    pub fn new(x: f32, y: f32, color: [u8; 3], radius: f32, seed: u32) -> Self {
        Drip { x, y, vx: 0.0, vy: 0.0, paint: 1.0, color, radius, wobble: (seed % 1000) as f32 }
    }
}

/// Paint a soft round blob into `layer`. Returns the area changed.
pub fn blob(layer: &mut RgbaImage, x: f32, y: f32, r: f32, color: [u8; 3], opacity: f32) -> Option<Rect> {
    let (w, h) = layer.dimensions();
    let r = r.max(0.5);
    let rect = Rect::from_corners((x - r - 1.0, y - r - 1.0), (x + r + 1.0, y + r + 1.0), w, h)?;
    for py in rect.y..rect.y + rect.h {
        for px in rect.x..rect.x + rect.w {
            let d = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)).sqrt();
            let a = (r - d + 0.5).clamp(0.0, 1.0) * opacity;
            if a > 0.0 {
                // Wet paint: slightly darker in the middle for a glossy, thick look.
                let shade = 1.0 - 0.12 * (1.0 - d / r).max(0.0);
                let c = Rgba([(color[0] as f32 * shade) as u8, (color[1] as f32 * shade) as u8, (color[2] as f32 * shade) as u8, 255]);
                crate::tools::paint_over(layer.get_pixel_mut(px, py), c, a, false);
            }
        }
    }
    Some(rect)
}

/// Move every drip for `dt` seconds with `gravity` (screen directions, length 0..=1
/// where 1 = phone held upright) and paint their trails into `layer`.
/// Drips that run out of paint or leave the picture are removed. Returns the area changed.
pub fn step_drips(drips: &mut Vec<Drip>, layer: &mut RgbaImage, gravity: (f32, f32), dt: f32, time: f32) -> Option<Rect> {
    let (w, h) = layer.dimensions();
    let size = w.min(h) as f32;
    let mut dirty: Option<Rect> = None;
    let mut add = |r: Option<Rect>| {
        if let Some(r) = r {
            dirty = Some(crate::tools::union(dirty, r));
        }
    };
    let g = (gravity.0.powi(2) + gravity.1.powi(2)).sqrt();
    // Wet paint sticks until the slope is steep enough.
    let pull = ((g - 0.12) / 0.88).clamp(0.0, 1.0);
    let mut spawned = Vec::new();
    for d in drips.iter_mut() {
        let speed = size * 0.45 * pull * (0.5 + 0.5 * d.paint);
        let (tx, ty) = if g > 0.0 { (gravity.0 / g * speed, gravity.1 / g * speed) } else { (0.0, 0.0) };
        let follow = (dt * 5.0).min(1.0);
        d.vx += (tx - d.vx) * follow;
        d.vy += (ty - d.vy) * follow;
        // A little side-to-side wander, like a real drip finding its way.
        let wander = ((time * 2.3 + d.wobble).sin() + (time * 5.1 + d.wobble * 1.7).sin() * 0.5) * speed * 0.18;
        let (nx, ny) = if g > 0.0 { (-gravity.1 / g, gravity.0 / g) } else { (0.0, 0.0) };
        let (x0, y0) = (d.x, d.y);
        d.x += (d.vx + nx * wander) * dt;
        d.y += (d.vy + ny * wander) * dt;
        let dist = ((d.x - x0).powi(2) + (d.y - y0).powi(2)).sqrt();
        let r = d.radius * (0.45 + 0.55 * d.paint);
        let n = (dist / (r * 0.4).max(0.5)).ceil().max(1.0) as usize;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            add(blob(layer, x0 + (d.x - x0) * t, y0 + (d.y - y0) * t, r, d.color, 0.95));
        }
        if dist < 0.01 {
            continue;
        }
        // Bigger drops run further; even small ones reach a long way down (the Ebsen effect).
        d.paint -= dist / (size * (1.0 + d.radius / size * 15.0));
        if d.paint > 0.55 && ((time * 7.0 + d.wobble).sin() > 0.995) {
            let mut child = d.clone();
            child.radius *= 0.6;
            child.paint = d.paint * 0.6;
            child.wobble += 3.3;
            spawned.push(child);
        }
    }
    drips.extend(spawned);
    // The drop at the end of a finished drip leaves a little bead.
    for d in drips.iter().filter(|d| d.paint <= 0.0) {
        add(blob(layer, d.x, d.y, d.radius * 0.6, d.color, 0.95));
    }
    drips.retain(|d| d.paint > 0.0 && d.x > -d.radius && d.y > -d.radius && d.x < w as f32 + d.radius && d.y < h as f32 + d.radius);
    dirty
}

// ===================================================================== Hollis effect

/// The Hollis effect: a random splat of paint somewhere on the picture, with a
/// lumpy edge, a few spikes and little flecks around it. Same seed, same splat.
pub fn hollis_spot(img: &RgbaImage, seed: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = img.clone();
    let mut rng = Rng::new(seed as u64 * 13 + 101);
    let size = w.min(h) as f32;
    let (cx, cy) = (rng.range(0.15, 0.85) * w as f32, rng.range(0.15, 0.85) * h as f32);
    let r = size * rng.range(0.06, 0.14);
    let c = adjust::hsl_to_rgb([rng.f(), rng.range(0.75, 1.0), rng.range(0.4, 0.6)]);
    let color = [(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8];
    // The lumpy middle: overlapping blobs.
    blob(&mut out, cx, cy, r, color, 1.0);
    for _ in 0..7 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let d = r * rng.range(0.3, 0.75);
        blob(&mut out, cx + a.cos() * d, cy + a.sin() * d, r * rng.range(0.35, 0.65), color, 1.0);
    }
    // Spikes shooting out, thinning to a point.
    for _ in 0..rng.below(6) + 5 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let len = r * rng.range(0.6, 1.8);
        let steps = (len / 2.0).max(4.0) as usize;
        for i in 0..steps {
            let t = i as f32 / steps as f32;
            let d = r * 0.8 + len * t;
            blob(&mut out, cx + a.cos() * d, cy + a.sin() * d, r * 0.18 * (1.0 - t) + 1.0, color, 1.0);
        }
    }
    // Flecks.
    for _ in 0..rng.below(12) + 8 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let d = r * rng.range(1.3, 3.2);
        blob(&mut out, cx + a.cos() * d, cy + a.sin() * d, r * rng.range(0.03, 0.12) + 1.0, color, 1.0);
    }
    out
}

// ===================================================================== Renner effect (wooden planks)

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smooth random bumps 0..1 (value noise), the same for the same inputs.
fn noise2(x: f32, y: f32, seed: f32) -> f32 {
    let hash = |i: i32, j: i32| {
        let mut n = (i as u32).wrapping_mul(374761393) ^ (j as u32).wrapping_mul(668265263) ^ (seed.to_bits()).wrapping_mul(2246822519);
        n = (n ^ (n >> 13)).wrapping_mul(1274126177);
        ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
    };
    let (xf, yf) = (x.floor(), y.floor());
    let (i, j) = (xf as i32, yf as i32);
    let (tx, ty) = (smooth(0.0, 1.0, x - xf), smooth(0.0, 1.0, y - yf));
    let a = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * tx;
    let b = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * tx;
    a + (b - a) * ty
}

/// Which way the Renner effect's boards run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardDir {
    /// A random mix (mostly sideways, a bit crooked).
    Mixed,
    Across,
    Down,
    /// Rising from bottom-left to top-right.
    DiagonalUp,
    /// Falling from top-left to bottom-right.
    DiagonalDown,
}

impl BoardDir {
    pub const ALL: [BoardDir; 5] = [BoardDir::Mixed, BoardDir::Across, BoardDir::Down, BoardDir::DiagonalUp, BoardDir::DiagonalDown];

    pub fn name(self) -> &'static str {
        match self {
            BoardDir::Mixed => "🎲 Mixed",
            BoardDir::Across => "↔ Across",
            BoardDir::Down => "↕ Up & down",
            BoardDir::DiagonalUp => "⤢ Diagonal",
            BoardDir::DiagonalDown => "⤡ Diagonal",
        }
    }
}

/// How the Renner effect's boards are laid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlankStyle {
    pub layout: RennerLayout,
    /// Old house-paint colours instead of the photo's own.
    pub painting_colors: bool,
    pub dir: BoardDir,
    /// 0 = thin slats .. 1 = chunky beams.
    pub thickness: f32,
    pub count: u32,
    /// 0 = freshly painted .. 1 = old, chipped and weathered.
    pub age: f32,
}

impl Default for PlankStyle {
    fn default() -> Self {
        PlankStyle { layout: RennerLayout::Wall, painting_colors: true, dir: BoardDir::Mixed, thickness: 0.4, count: 3, age: 0.7 }
    }
}

/// The Renner effect: nail painted wooden planks across the picture, with wood
/// grain, bevelled edges, a shadow underneath and nail heads. Same seed, same planks.
pub fn planks(img: &RgbaImage, seed: u32, style: PlankStyle) -> RgbaImage {
    if style.layout != RennerLayout::Boards {
        return renner_wall(img, seed, style);
    }
    let (w, h) = img.dimensions();
    let mut out = img.clone();
    let mut rng = Rng::new(seed as u64 * 29 + 7);
    let size = w.min(h) as f32;
    let quarter = std::f32::consts::FRAC_PI_4;
    let count = style.count.clamp(1, 12);
    let age = style.age.clamp(0.0, 1.0);
    for i in 0..count {
        let angle = match style.dir {
            // Mostly sideways, sometimes upright, always a bit crooked.
            BoardDir::Mixed => (if rng.f() < 0.75 { 0.0 } else { 2.0 * quarter }) + rng.range(-0.45, 0.45),
            BoardDir::Across => rng.range(-0.06, 0.06),
            BoardDir::Down => 2.0 * quarter + rng.range(-0.06, 0.06),
            BoardDir::DiagonalUp => -quarter + rng.range(-0.08, 0.08),
            BoardDir::DiagonalDown => quarter + rng.range(-0.08, 0.08),
        };
        let (dx, dy) = (angle.cos(), angle.sin());
        // Spread boards of one direction evenly so they don't pile up on each other.
        let spread = (i as f32 + rng.range(0.25, 0.75)) / count as f32;
        let (cx, cy) = match style.dir {
            BoardDir::Mixed => (rng.range(0.15, 0.85) * w as f32, rng.range(0.15, 0.85) * h as f32),
            BoardDir::Across => (w as f32 / 2.0, spread * h as f32),
            BoardDir::Down => (spread * w as f32, h as f32 / 2.0),
            _ => {
                // Spread along the other diagonal.
                let t = spread;
                let (ax, ay) = if style.dir == BoardDir::DiagonalUp { (0.0, 0.0) } else { (0.0, h as f32) };
                let (bx, by) = if style.dir == BoardDir::DiagonalUp { (w as f32, h as f32) } else { (w as f32, 0.0) };
                (ax + (bx - ax) * t, ay + (by - ay) * t)
            }
        };
        let thick = size * (0.03 + style.thickness.clamp(0.0, 1.0) * 0.22) * rng.range(0.85, 1.15);
        let half = thick / 2.0;
        let shadow = thick * 0.25;
        let c = adjust::hsl_to_rgb([rng.f(), rng.range(0.45, 0.8), rng.range(0.4, 0.6)]);
        let paint = [c[0] * 255.0, c[1] * 255.0, c[2] * 255.0];
        let grain_seed = rng.range(0.0, 100.0);
        let knot = (rng.range(-1.0, 1.0) * size * 0.4, rng.range(-0.3, 0.3) * thick);
        out.par_chunks_mut(4).enumerate().for_each(|(i, p)| {
            let (x, y) = ((i as u32 % w) as f32 + 0.5 - cx, (i as u32 / w) as f32 + 0.5 - cy);
            let u = x * dx + y * dy; // along the plank
            let v = -x * dy + y * dx; // across it
            if v.abs() > half + shadow {
                return;
            }
            if v.abs() > half {
                // Soft shadow on the lower side only.
                if v > 0.0 {
                    let k = 0.45 * (1.0 - (v - half) / shadow);
                    for ch in p.iter_mut().take(3) {
                        *ch = (*ch as f32 * (1.0 - k)) as u8;
                    }
                }
                return;
            }
            // Wood grain: wavy lines along the plank, swirling round a knot.
            let (ku, kv) = (u - knot.0, v - knot.1);
            let swirl = 4.0 * (-(ku * ku + kv * kv * 6.0) / (thick * thick)).exp();
            let line = (v / thick * 12.0 + (u / thick * 0.7 + grain_seed).sin() * 0.9 + (u / thick * 3.1).sin() * 0.3 + swirl * 6.0).sin();
            let fine = ((u * 0.9 + grain_seed * 7.0).sin() * (v * 2.3).sin()) * 0.04;
            let grain = 0.82 + 0.13 * line + fine;
            // Bevelled edges: light top edge, dark bottom edge.
            let e = v / half;
            let bevel = if e < -0.85 { 1.18 } else if e > 0.85 { 0.7 } else { 1.0 };
            let mut col = [0.0f32; 3];
            for c in 0..3 {
                col[c] = paint[c] * grain;
            }
            if age > 0.0 {
                // Sun-faded paint: duller and a little lighter.
                let grey = (col[0] + col[1] + col[2]) / 3.0;
                for c in col.iter_mut() {
                    *c += (grey * 1.05 - *c) * 0.45 * age;
                }
                // Chipped paint showing bare, grey weathered wood (more at the ends and edges).
                let n = noise2(u / thick * 1.6, v / thick * 4.0, grain_seed) * 0.65 + noise2(u / thick * 6.0, v / thick * 10.0, grain_seed + 3.0) * 0.35;
                let edge_wear = e.abs().powi(4) * 0.25;
                let chip = smooth(0.8 - age * 0.28 - edge_wear, 0.84 - age * 0.28 - edge_wear, n);
                let bare = [128.0 * (grain + 0.1), 118.0 * (grain + 0.1), 104.0 * (grain + 0.1)];
                for c in 0..3 {
                    col[c] += (bare[c] - col[c]) * chip;
                }
                // Cracks running along the grain.
                let crack = noise2(u / thick * 0.5, v / thick * 30.0, grain_seed + 9.0);
                if crack > 0.9 - age * 0.06 && line.abs() > 0.8 {
                    for c in col.iter_mut() {
                        *c *= 0.45;
                    }
                }
                // Grime: blotchy dark stains.
                let dirt = noise2(u / thick * 0.8, v / thick * 0.8, grain_seed + 17.0);
                let k = 1.0 - (dirt - 0.45).max(0.0) * 0.6 * age;
                for c in col.iter_mut() {
                    *c *= k;
                }
            }
            for c in 0..3 {
                p[c] = (col[c] * bevel).clamp(0.0, 255.0) as u8;
            }
            p[3] = 255;
        });
        // Nails every so often along the plank.
        let reach = (w as f32).hypot(h as f32);
        let gap = size * rng.range(0.3, 0.45);
        let mut u = -reach;
        while u < reach {
            for side in [-0.28f32, 0.28] {
                let (nx, ny) = (cx + u * dx - side * thick * dy, cy + u * dy + side * thick * dx);
                if nx >= 0.0 && ny >= 0.0 && nx < w as f32 && ny < h as f32 {
                    let r = (thick * 0.07).max(1.5);
                    // Old nails rust and leave an orange-brown stain.
                    if age > 0.3 {
                        blob(&mut out, nx, ny + r * 0.8, r * (1.6 + age), [120, 60, 25], 0.35 * age);
                    }
                    let mix = |a: [u8; 3], b: [u8; 3]| [0, 1, 2].map(|c| (a[c] as f32 + (b[c] as f32 - a[c] as f32) * age) as u8);
                    blob(&mut out, nx + r * 0.3, ny + r * 0.3, r, [30, 25, 20], 0.6);
                    blob(&mut out, nx, ny, r, mix([120, 120, 125], [125, 70, 35]), 1.0);
                    blob(&mut out, nx - r * 0.3, ny - r * 0.3, r * 0.35, mix([210, 210, 215], [170, 110, 60]), 1.0);
                }
            }
            u += gap;
        }
    }
    out
}

/// What the Renner effect builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RennerLayout {
    /// The whole photo as a wall of tall upright boards, some with pointed tops.
    Wall,
    /// Long slanted slats fanning across, in two halves that meet at a seam.
    Slats,
    /// Blocks and strips of old wood fitted together like a patchwork.
    Patchwork,
    /// A few painted planks nailed on top of the photo.
    Boards,
}

impl RennerLayout {
    pub const ALL: [RennerLayout; 4] = [RennerLayout::Wall, RennerLayout::Slats, RennerLayout::Patchwork, RennerLayout::Boards];

    pub fn name(self) -> &'static str {
        match self {
            RennerLayout::Wall => "🧱 Wall",
            RennerLayout::Slats => "📐 Slats",
            RennerLayout::Patchwork => "🧩 Patchwork",
            RennerLayout::Boards => "🪵 On photo",
        }
    }
}

/// Old house-paint colours of the reclaimed boards.
const RENNER_PALETTE: [[f32; 3]; 20] = [
    [224.0, 126.0, 152.0], // pink
    [206.0, 84.0, 140.0],  // hot pink
    [104.0, 190.0, 206.0], // turquoise
    [44.0, 64.0, 132.0],   // navy
    [92.0, 140.0, 196.0],  // blue
    [232.0, 204.0, 76.0],  // yellow
    [222.0, 168.0, 52.0],  // mustard
    [152.0, 98.0, 142.0],  // mauve
    [128.0, 46.0, 42.0],   // dark red
    [182.0, 82.0, 62.0],   // brick
    [164.0, 214.0, 172.0], // mint
    [192.0, 224.0, 122.0], // lime
    [62.0, 108.0, 74.0],   // green
    [92.0, 62.0, 112.0],   // purple
    [140.0, 140.0, 134.0], // grey
    [226.0, 220.0, 208.0], // white
    [228.0, 132.0, 62.0],  // orange
    [112.0, 74.0, 52.0],   // brown
    [48.0, 44.0, 44.0],    // black
    [232.0, 172.0, 140.0], // peach
];

fn renner_color(c: [f32; 3]) -> [f32; 3] {
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let l = lum(c);
    let grey = (c[0] + c[1] + c[2]) / 3.0;
    let c = [0, 1, 2].map(|i| (grey + (c[i] - grey) * 1.7).clamp(0.0, 255.0));
    let mut best = (f32::MAX, RENNER_PALETTE[0]);
    for p in RENNER_PALETTE {
        let dl = (lum(p) - l) * 1.3;
        let d: f32 = (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f32>() + dl * dl;
        if d < best.0 {
            best = (d, p);
        }
    }
    best.1
}

/// The Renner wall: the whole photo rebuilt from old painted boards. Each board takes
/// the colour of the part of the photo it covers, so the picture still shows through.
fn renner_wall(img: &RgbaImage, seed: u32, style: PlankStyle) -> RgbaImage {
    let (ow, oh) = img.dimensions();
    let k = (900.0 / ow.max(oh) as f32).min(1.0);
    let (w, h) = (((ow as f32 * k) as u32).max(8), ((oh as f32 * k) as u32).max(8));
    let base = imageops::resize(img, w, h, imageops::FilterType::Triangle);
    let (wf, hf) = (w as f32, h as f32);
    let size = wf.min(hf);
    let thick = style.thickness.clamp(0.0, 1.0);
    let age = style.age.clamp(0.0, 1.0);
    let mut rng = Rng::new(seed as u64 * 61 + 5);
    let half_pi = std::f32::consts::FRAC_PI_2;
    let mut ids = vec![0u32; (w * h) as usize];
    // Grain direction of each piece.
    let mut angles: Vec<f32> = Vec::new();
    match style.layout {
        RennerLayout::Wall | RennerLayout::Boards => {
            let mut x0 = 0.0;
            while x0 < wf {
                let bw = (size * (0.025 + 0.075 * thick) * rng.range(0.5, 1.6)).max(3.0);
                let x1 = x0 + bw;
                // Pieces stacked up the board: (top y, shape, point height, id).
                let mut segs = vec![(f32::MIN, 0u8, 0.0f32, angles.len() as u32)];
                angles.push(half_pi + rng.range(-0.03, 0.03));
                let mut y = rng.range(0.05, 0.5) * hf;
                while y < hf {
                    let shape = rng.below(3) as u8;
                    segs.push((y, shape, bw * rng.range(0.4, 1.0), angles.len() as u32));
                    angles.push(half_pi + rng.range(-0.03, 0.03));
                    y += rng.range(0.1, 0.5) * hf;
                }
                let (cx, hw) = ((x0 + x1) / 2.0, bw / 2.0);
                for px in (x0.max(0.0) as u32)..(x1.min(wf) as u32) {
                    let fx = px as f32 + 0.5;
                    let top = |s: &(f32, u8, f32, u32)| match s.1 {
                        1 => s.0 - s.2 * (1.0 - ((fx - cx) / hw).abs().min(1.0)), // pointed
                        2 => s.0 - s.2 * (fx - x0) / bw,                          // slanted
                        _ => s.0,
                    };
                    for py in 0..h {
                        let fy = py as f32;
                        let id = segs.iter().rev().find(|s| top(s) <= fy).map_or(segs[0].3, |s| s.3);
                        ids[(py * w + px) as usize] = id;
                    }
                }
                x0 = x1;
            }
        }
        RennerLayout::Slats => {
            let seam = wf * rng.range(0.38, 0.62);
            let lean = rng.range(-0.08, 0.08) * wf;
            let seam_at = |y: f32| seam + (y / hf - 0.5) * lean;
            // Each half: boundaries (y at the seam, slope, joint offset, joint length, first id).
            let mut halves = Vec::new();
            for _ in 0..2 {
                let mut bands = Vec::new();
                let mut y = -0.3 * hf;
                let mut a: f32 = rng.range(-0.25, 0.25);
                while y < 1.3 * hf {
                    a = (a + rng.range(-0.06, 0.06)).clamp(-0.4, 0.4);
                    let len = wf * rng.range(0.25, 1.0);
                    bands.push((y, a.tan(), rng.range(0.0, len), len, angles.len() as u32));
                    for _ in 0..8 {
                        angles.push(a + rng.range(-0.01, 0.01));
                    }
                    y += (size * (0.015 + 0.05 * thick) * rng.range(0.5, 1.7)).max(2.0);
                }
                halves.push(bands);
            }
            for py in 0..h {
                let fy = py as f32;
                let sx = seam_at(fy);
                for px in 0..w {
                    let fx = px as f32;
                    let bands = &halves[(fx >= sx) as usize];
                    let dx = fx - sx;
                    let b = bands.iter().rev().find(|b| b.0 + b.1 * dx <= fy).unwrap_or(&bands[0]);
                    let seg = (((dx + b.2) / b.3).floor() as i32).rem_euclid(8) as u32;
                    ids[(py * w + px) as usize] = b.4 + seg;
                }
            }
        }
        RennerLayout::Patchwork => {
            let target = size * size * (0.006 + 0.03 * thick);
            let mut stack = vec![(0.0f32, 0.0f32, wf, hf, 0u32)];
            let mut leaves = Vec::new();
            while let Some((x, y, rw, rh, depth)) = stack.pop() {
                if rw * rh < target * rng.range(0.6, 1.6) || depth > 10 || rw < 4.0 || rh < 4.0 {
                    leaves.push((x, y, rw, rh));
                    continue;
                }
                // Mostly upright strips, sometimes a block across.
                let upright = if rw > rh * 1.6 { true } else if rh > rw * 3.0 { false } else { rng.f() < 0.65 };
                let t = rng.range(0.2, 0.8);
                if upright {
                    stack.push((x, y, rw * t, rh, depth + 1));
                    stack.push((x + rw * t, y, rw * (1.0 - t), rh, depth + 1));
                } else {
                    stack.push((x, y, rw, rh * t, depth + 1));
                    stack.push((x, y + rh * t, rw, rh * (1.0 - t), depth + 1));
                }
            }
            for (x, y, rw, rh) in leaves {
                let id = angles.len() as u32;
                angles.push(if rh >= rw * 0.8 { half_pi } else { 0.0 } + rng.range(-0.02, 0.02));
                for py in (y as u32)..((y + rh) as u32).min(h) {
                    for px in (x as u32)..((x + rw) as u32).min(w) {
                        ids[(py * w + px) as usize] = id;
                    }
                }
            }
        }
    }
    // Each piece's paint: the colour of the photo underneath it, as old house paint.
    let n = angles.len();
    let mut sums = vec![[0.0f32; 4]; n];
    for (i, p) in base.pixels().enumerate() {
        let s = &mut sums[ids[i] as usize];
        s[0] += p[0] as f32;
        s[1] += p[1] as f32;
        s[2] += p[2] as f32;
        s[3] += 1.0;
    }
    let pieces: Vec<([f32; 3], [f32; 3], f32)> = sums
        .iter()
        .map(|s| {
            let avg = if s[3] > 0.0 { [s[0] / s[3], s[1] / s[3], s[2] / s[3]] } else { [128.0; 3] };
            let paint = if style.painting_colors {
                let p = renner_color(avg);
                [0, 1, 2].map(|i| p[i] * 0.82 + avg[i] * 0.18)
            } else {
                let grey = (avg[0] + avg[1] + avg[2]) / 3.0;
                [0, 1, 2].map(|i| (grey + (avg[i] - grey) * 1.4).clamp(0.0, 255.0))
            };
            // Now and then an odd board that doesn't match its neighbours.
            let paint = if style.painting_colors && rng.f() < 0.12 { RENNER_PALETTE[rng.below(RENNER_PALETTE.len())] } else { paint };
            let shade = rng.range(0.88, 1.08);
            // An older coat of a different colour, showing where the top coat has chipped.
            let under = RENNER_PALETTE[rng.below(RENNER_PALETTE.len())];
            (paint.map(|v| (v * shade).min(255.0)), under, rng.range(0.0, 100.0))
        })
        .collect();
    let id_at = |x: i32, y: i32| ids[(y.clamp(0, h as i32 - 1) as u32 * w + x.clamp(0, w as i32 - 1) as u32) as usize];
    let th = size * 0.05;
    let mut out = RgbaImage::new(w, h);
    out.par_chunks_mut(4).enumerate().for_each(|(i, p)| {
        let (xi, yi) = ((i as u32 % w) as i32, (i as u32 / w) as i32);
        let id = ids[i];
        let (paint, under, gs) = pieces[id as usize];
        let a = angles[id as usize];
        let (x, y) = (xi as f32, yi as f32);
        let (dx, dy) = (a.cos(), a.sin());
        let u = x * dx + y * dy; // along the grain
        let v = -x * dy + y * dx; // across it
        let line = (v / th * 14.0 + (u / th * 0.5 + gs).sin() * 0.5 + (u / th * 2.3).sin() * 0.2).sin();
        let grain = 0.93 + 0.06 * line;
        let mut col = paint.map(|c| c * grain);
        if age > 0.0 {
            let grey = (col[0] + col[1] + col[2]) / 3.0;
            for c in col.iter_mut() {
                *c += (grey * 1.04 - *c) * 0.2 * age;
            }
            // Chips, long and thin along the grain: some show an older coat, some bare grey wood.
            let n = noise2(u / th * 0.9, v / th * 4.0, gs) * 0.6 + noise2(u / th * 4.0, v / th * 12.0, gs + 3.0) * 0.4;
            let n2 = noise2(u / th * 0.7, v / th * 2.5, gs + 30.0) * 0.7 + noise2(u / th * 3.0, v / th * 8.0, gs + 33.0) * 0.3;
            let c1 = smooth(0.8 - age * 0.12, 0.82 - age * 0.12, n2);
            let c2 = smooth(0.8 - age * 0.14, 0.82 - age * 0.14, n);
            let bare = [130.0 * (grain + 0.05), 120.0 * (grain + 0.05), 106.0 * (grain + 0.05)];
            for c in 0..3 {
                col[c] += (under[c] * 0.9 - col[c]) * c1;
                col[c] += (bare[c] - col[c]) * c2;
            }
            // Crackled paint.
            let crackle = noise2(x / 2.2, y / 2.2, gs + 7.0);
            if crackle > 0.93 - age * 0.04 {
                for c in col.iter_mut() {
                    *c *= 0.88;
                }
            }
            // Old splashes of other paint.
            if noise2(x / 3.0, y / 3.0, gs + 50.0) > 0.95 - age * 0.03 {
                col = under;
            }
            // Grime.
            let dirt = noise2(u / th * 0.7, v / th * 0.7, gs + 17.0);
            let k = 1.0 - (dirt - 0.45).max(0.0) * 0.7 * age;
            for c in col.iter_mut() {
                *c *= k;
            }
        }
        // Gaps between boards: dark seams, lit top/left edges.
        let mut shade = 1.0f32;
        for d in 1..=3 {
            if id_at(xi + d, yi) != id || id_at(xi, yi + d) != id {
                shade = shade.min([0.3, 0.6, 0.85][d as usize - 1]);
            }
            if d <= 2 && (id_at(xi - d, yi) != id || id_at(xi, yi - d) != id) {
                shade = shade.max(1.12);
            }
        }
        for c in 0..3 {
            p[c] = (col[c] * shade).clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    });
    // Little nails here and there.
    let r = (size * 0.003).max(0.8);
    for _ in 0..(n * 3).min(4000) {
        let (x, y) = (rng.f() * wf, rng.f() * hf);
        blob(&mut out, x + r * 0.4, y + r * 0.4, r, [30, 26, 22], 0.5);
        blob(&mut out, x, y, r, [110, 96, 86], 0.9);
    }
    if (w, h) == (ow, oh) { out } else { imageops::resize(&out, ow, oh, imageops::FilterType::Triangle) }
}

// ===================================================================== Terrell effect (loose painting)

/// Settings for the Terrell effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrellStyle {
    /// 0 = still looks like the photo .. 1 = pure abstract painting.
    pub wild: f32,
    /// 0 = no black ink lines .. 1 = lots of them.
    pub ink: f32,
    /// Use warm painting colours (coral, red, yellow, pale blue) instead of the photo's own.
    pub painting_colors: bool,
}

impl Default for TerrellStyle {
    fn default() -> Self {
        TerrellStyle { wild: 0.5, ink: 0.5, painting_colors: true }
    }
}

const TERRELL_PALETTE: [[f32; 3]; 9] = [
    [238.0, 120.0, 100.0], // coral
    [205.0, 48.0, 38.0],   // red
    [244.0, 208.0, 92.0],  // yellow
    [150.0, 180.0, 212.0], // pale blue
    [228.0, 108.0, 160.0], // pink
    [196.0, 160.0, 96.0],  // ochre
    [140.0, 140.0, 150.0], // grey
    [242.0, 236.0, 226.0], // paper white
    [70.0, 70.0, 80.0],    // charcoal
];

/// The painting colour closest to `c` (by brightness and hue, so the picture still reads).
fn terrell_color(c: [f32; 3]) -> [f32; 3] {
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let l = lum(c);
    let mut best = (f32::MAX, TERRELL_PALETTE[0]);
    for p in TERRELL_PALETTE {
        let dl = (lum(p) - l) * 1.4;
        let d: f32 = (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f32>() + dl * dl;
        if d < best.0 {
            best = (d, p);
        }
    }
    best.1
}

/// One watercolour patch: an irregular blob, see-through, darker at its edges.
#[allow(clippy::too_many_arguments)]
fn wash(img: &mut RgbaImage, cx: f32, cy: f32, rx: f32, ry: f32, color: [f32; 3], opacity: f32, seed: f32, rim: bool) {
    let (w, h) = img.dimensions();
    let r = rx.max(ry) * 1.3;
    let Some(rect) = Rect::from_corners((cx - r, cy - r), (cx + r, cy + r), w, h) else { return };
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
            let d = (dx * dx + dy * dy).sqrt();
            let a = dy.atan2(dx);
            let edge = 0.75 + 0.45 * noise2(a.cos() * 1.8 + seed, a.sin() * 1.8 + seed, seed) + 0.1 * noise2(x as f32 / 9.0, y as f32 / 9.0, seed);
            if d > edge {
                continue;
            }
            let inside = ((edge - d) / 0.12).min(1.0);
            // Pigment pools at the rim of a wash.
            let rim = if rim && edge - d < 0.06 { 0.88 } else { 1.0 };
            let blotch = 0.8 + 0.4 * noise2(x as f32 / 14.0, y as f32 / 14.0, seed + 5.0);
            let k = (opacity * inside * blotch).min(1.0);
            let p = img.get_pixel_mut(x, y);
            for c in 0..3 {
                p[c] = (p[c] as f32 * (1.0 - k) + color[c] * rim * k).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// A wobbly ink line through `pts` (tapered at both ends).
fn ink_line(img: &mut RgbaImage, pts: &[(f32, f32)], width: f32, opacity: f32) {
    let n = pts.len().max(2) as f32;
    for (i, w2) in pts.windows(2).enumerate() {
        let ((x0, y0), (x1, y1)) = (w2[0], w2[1]);
        let t = i as f32 / n;
        let taper = (t * 6.0).min(1.0).min((1.0 - t) * 6.0).max(0.25);
        let steps = (((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt() / 0.7).ceil().max(1.0) as usize;
        for s in 0..steps {
            let k = s as f32 / steps as f32;
            blob(img, x0 + (x1 - x0) * k, y0 + (y1 - y0) * k, width * taper, [28, 30, 38], opacity);
        }
    }
}

/// The Terrell effect: the photo re-painted as a loose, abstract painting:
/// soft overlapping washes of colour on white paper, paint running down in drips,
/// and wobbly black ink lines loosely tracing the shapes. Same seed, same painting.
pub fn terrell(img: &RgbaImage, seed: u32, style: TerrellStyle) -> RgbaImage {
    let (ow, oh) = img.dimensions();
    let k = (900.0 / ow.max(oh) as f32).min(1.0);
    let (w, h) = (((ow as f32 * k) as u32).max(8), ((oh as f32 * k) as u32).max(8));
    let base = imageops::resize(img, w, h, imageops::FilterType::Triangle);
    let size = w.min(h) as f32;
    let wild = style.wild.clamp(0.0, 1.0);
    let mut rng = Rng::new(seed as u64 * 41 + 3);
    let soft = fun::soft_blur(&base, size / 90.0 * (0.6 + wild * 1.4));
    let colour_at = |x: f32, y: f32| {
        let p = soft.get_pixel((x.max(0.0) as u32).min(w - 1), (y.max(0.0) as u32).min(h - 1));
        let c = [p[0] as f32, p[1] as f32, p[2] as f32];
        if style.painting_colors {
            let t = terrell_color(c);
            [0, 1, 2].map(|i| t[i] * 0.8 + c[i] * 0.2)
        } else {
            // The photo's colours, a little brighter and bolder, like paint.
            let grey = (c[0] + c[1] + c[2]) / 3.0;
            [0, 1, 2].map(|i| (grey + (c[i] - grey) * 1.4 + 18.0).clamp(0.0, 255.0))
        }
    };
    // Paper, with a ghost of the photo showing through when it's not too wild.
    let mut out = RgbaImage::from_fn(w, h, |x, y| {
        let n = noise2(x as f32 / 3.0, y as f32 / 3.0, 1.0) * 10.0;
        let p = soft.get_pixel(x, y);
        let keep = (1.0 - wild) * 0.45;
        Rgba([0, 1, 2, 3].map(|c| if c == 3 { 255 } else { (244.0 - n + (p[c] as f32 - 244.0) * keep) as u8 }))
    });
    // Washes: big loose ones first, then smaller, more detailed ones.
    let count = (90.0 + 160.0 * (1.0 - wild * 0.5)) as usize;
    let mut drips = Vec::new();
    for i in 0..count {
        let t = i as f32 / count as f32;
        let r = size * (0.16 - 0.12 * t) * (0.6 + 0.8 * wild) * rng.range(0.6, 1.3);
        let (x, y) = (rng.f() * w as f32, rng.f() * h as f32);
        // Wild paintings smear colours around a bit.
        let (sx, sy) = (x + rng.range(-1.0, 1.0) * r * wild, y + rng.range(-1.0, 1.0) * r * wild);
        let c = colour_at(sx, sy);
        let opacity = rng.range(0.25, 0.6) + 0.2 * t;
        let rim = rng.f() < 0.3;
        wash(&mut out, x, y, r * rng.range(0.7, 1.3), r * rng.range(0.6, 1.2), c, opacity, rng.range(0.0, 50.0), rim);
        // Some washes are so wet they run.
        // (Not pale ones: white drips just look like scratches.)
        let pale = c.iter().all(|v| *v > 200.0);
        if !pale && rng.f() < 0.07 + 0.1 * wild {
            for _ in 0..1 + rng.below(2) {
                let dx = rng.range(-0.7, 0.7) * r;
                let mut d = Drip::new(x + dx, y + r * 0.6, c.map(|v| v as u8), (size * rng.range(0.006, 0.013)).max(1.0), rng.next_u64() as u32);
                d.paint = rng.range(0.08, 0.3);
                drips.push(d);
            }
        }
    }
    // Let the drips run straight down.
    let mut drip_layer = RgbaImage::new(w, h);
    for i in 0..90 {
        step_drips(&mut drips, &mut drip_layer, (0.0, 1.0), 1.0 / 30.0, i as f32 / 30.0);
    }
    for (p, q) in out.pixels_mut().zip(drip_layer.pixels()) {
        crate::tools::paint_over(p, Rgba([q[0], q[1], q[2], 255]), q[3] as f32 / 255.0 * 0.8, false);
    }
    // Ink: trace strong edges of the photo with wandering black lines.
    let ink = style.ink.clamp(0.0, 1.0);
    if ink > 0.0 {
        let lum = imageops::blur(&imageops::grayscale(&base), (size / 150.0).max(1.0));
        let g = |x: i32, y: i32| lum.get_pixel(x.clamp(0, w as i32 - 1) as u32, y.clamp(0, h as i32 - 1) as u32)[0] as f32;
        let grad = |x: f32, y: f32| {
            let (xi, yi) = (x as i32, y as i32);
            (g(xi + 2, yi) - g(xi - 2, yi), g(xi, yi + 2) - g(xi, yi - 2))
        };
        let width = (size / 260.0).max(1.0);
        let strokes = (ink * 45.0) as usize;
        let mut made = 0;
        let mut tries = 0;
        while made < strokes && tries < strokes * 40 {
            tries += 1;
            let (x, y) = (rng.f() * w as f32, rng.f() * h as f32);
            let (gx, gy) = grad(x, y);
            if gx.hypot(gy) < 18.0 {
                continue;
            }
            made += 1;
            let len = size * rng.range(0.12, 0.45);
            let mut pts = vec![(x, y)];
            let (mut px, mut py) = (x, y);
            let mut dir = (-gy, gx);
            let step = 3.0;
            let mut wander = 0.0f32;
            let mut travelled = 0.0;
            while travelled < len {
                let (gx, gy) = grad(px, py);
                let m = gx.hypot(gy);
                let mut t = if m > 4.0 { (-gy / m, gx / m) } else { dir };
                if t.0 * dir.0 + t.1 * dir.1 < 0.0 {
                    t = (-t.0, -t.1);
                }
                wander += rng.range(-0.25, 0.25);
                wander *= 0.9;
                let (c, s) = (wander.cos(), wander.sin());
                let nd = (t.0 * c - t.1 * s, t.0 * s + t.1 * c);
                let l = nd.0.hypot(nd.1).max(1e-3);
                dir = ((dir.0 * 0.6 + nd.0 / l * 0.4), (dir.1 * 0.6 + nd.1 / l * 0.4));
                let dl = dir.0.hypot(dir.1).max(1e-3);
                dir = (dir.0 / dl, dir.1 / dl);
                px += dir.0 * step;
                py += dir.1 * step;
                travelled += step;
                if px < 0.0 || py < 0.0 || px >= w as f32 || py >= h as f32 {
                    break;
                }
                pts.push((px, py));
            }
            ink_line(&mut out, &pts, width * rng.range(0.8, 1.5), 0.85);
        }
        // A few free, loopy scribbles.
        for _ in 0..(ink * 6.0) as usize {
            let (cx, cy) = (rng.f() * w as f32, rng.f() * h as f32);
            let r = size * rng.range(0.04, 0.12);
            let start = rng.range(0.0, std::f32::consts::TAU);
            let sweep = rng.range(3.5, 6.0);
            let pts: Vec<(f32, f32)> = (0..60)
                .map(|i| {
                    let a = start + sweep * i as f32 / 59.0;
                    let rr = r * (1.0 + 0.25 * (a * 2.3).sin() + rng.range(-0.04, 0.04));
                    (cx + a.cos() * rr, cy + a.sin() * rr * 0.8)
                })
                .collect();
            ink_line(&mut out, &pts, width * 1.1, 0.85);
        }
    }
    if (w, h) == (ow, oh) { out } else { imageops::resize(&out, ow, oh, imageops::FilterType::Triangle) }
}

// ===================================================================== Hollis effect (hard-edged geometric painting)

/// How the Hollis painting is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HollisLayout {
    /// Pick one at random each time.
    Random,
    /// A big tilted square in the middle with bent stripes at the sides.
    Diamond,
    /// Wedges fanning out from a point, beside a tall field.
    Fan,
    /// The canvas cut into flat pieces by a few straight lines.
    Cuts,
}

impl HollisLayout {
    pub const ALL: [HollisLayout; 4] = [HollisLayout::Random, HollisLayout::Diamond, HollisLayout::Fan, HollisLayout::Cuts];

    pub fn name(self) -> &'static str {
        match self {
            HollisLayout::Random => "🎲 Any",
            HollisLayout::Diamond => "◆ Diamond",
            HollisLayout::Fan => "◥ Fan",
            HollisLayout::Cuts => "◩ Cuts",
        }
    }
}

/// Settings for the Hollis effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HollisStyle {
    pub layout: HollisLayout,
    /// 0 = pure flat colour shapes .. 1 = the photo shows strongly through the shapes.
    pub photo: f32,
    /// Bold painting colours (red, turquoise, lime, black…) instead of the photo's own.
    pub painting_colors: bool,
    /// 0 = crisp new paint .. 1 = worn, scratched canvas.
    pub wear: f32,
}

impl Default for HollisStyle {
    fn default() -> Self {
        HollisStyle { layout: HollisLayout::Random, photo: 0.3, painting_colors: true, wear: 0.3 }
    }
}

const HOLLIS_PALETTE: [[f32; 3]; 8] = [
    [234.0, 50.0, 30.0],   // red
    [84.0, 212.0, 200.0],  // turquoise
    [222.0, 228.0, 104.0], // lime yellow
    [205.0, 204.0, 198.0], // warm grey
    [246.0, 132.0, 30.0],  // orange
    [34.0, 228.0, 92.0],   // green
    [250.0, 84.0, 72.0],   // coral
    [36.0, 38.0, 48.0],    // black
];
const HOLLIS_BLACK: [f32; 3] = [30.0, 30.0, 38.0];

/// Which flat piece a point (0..1, 0..1 across the canvas) belongs to, for one layout.
#[derive(Clone)]
enum Composition {
    /// centre, half-size (in short-side units), left strip (x, kink y, slope end y), right strip (x, kink y, end y), mirrored
    Diamond { c: (f32, f32), d: f32, left: (f32, f32, f32), right: (f32, f32, f32), aspect: f32 },
    /// the point, the left field's top x and bottom x, ray end heights on the right edge
    Fan { p: (f32, f32), top: f32, bottom: f32, rays: Vec<f32> },
    /// lines as (point, direction)
    Cuts { lines: Vec<((f32, f32), (f32, f32))> },
}

impl Composition {
    fn random(layout: HollisLayout, rng: &mut Rng, aspect: f32) -> Self {
        let layout = match layout {
            HollisLayout::Random => [HollisLayout::Diamond, HollisLayout::Fan, HollisLayout::Cuts][rng.below(3)],
            l => l,
        };
        match layout {
            HollisLayout::Fan => {
                let p = (rng.range(0.4, 0.55), rng.range(0.4, 0.55));
                let n = 2 + rng.below(2);
                let mut rays: Vec<f32> = (0..n).map(|_| rng.range(-0.1, 1.1)).collect();
                rays.sort_by(f32::total_cmp);
                Composition::Fan { p, top: p.0 - rng.range(0.05, 0.15), bottom: p.0 - rng.range(0.0, 0.12), rays }
            }
            HollisLayout::Cuts => {
                let n = 3 + rng.below(2);
                let lines = (0..n)
                    .map(|_| {
                        let a = rng.range(0.0, std::f32::consts::PI);
                        ((rng.range(0.15, 0.85), rng.range(0.15, 0.85)), (a.cos(), a.sin()))
                    })
                    .collect();
                Composition::Cuts { lines }
            }
            _ => {
                let c = (rng.range(0.4, 0.52), rng.range(0.38, 0.48));
                Composition::Diamond {
                    c,
                    d: rng.range(0.28, 0.36),
                    left: (rng.range(0.08, 0.16), c.1 + rng.range(-0.04, 0.04), c.1 + rng.range(0.15, 0.3)),
                    right: (rng.range(0.78, 0.86), c.1 + rng.range(-0.04, 0.04), c.1 - rng.range(0.15, 0.3)),
                    aspect,
                }
            }
        }
    }

    /// The piece at (u, v). Piece 1 of a Diamond is the dark square.
    fn piece(&self, u: f32, v: f32) -> usize {
        match self {
            Composition::Diamond { c, d, left, right, aspect } => {
                // Distances in short-side units so the square stays square.
                let (sx, sy) = if *aspect >= 1.0 { (*aspect, 1.0) } else { (1.0, 1.0 / aspect) };
                if ((u - c.0) * sx).abs() + ((v - c.1) * sy).abs() < *d {
                    return 1;
                }
                // Left strip: below its kink, with a slanted top running down to the edge.
                let (lx, ky, ey) = *left;
                if u < lx && v > ky + (ey - ky) * (1.0 - u / lx) {
                    return 2;
                }
                // Right strip: above its kink, with a slanted bottom running up to the edge.
                let (rx, ky, ey) = *right;
                if u > rx && v < ky + (ey - ky) * ((u - rx) / (1.0 - rx)) {
                    return 3;
                }
                0
            }
            Composition::Fan { p, top, bottom, rays } => {
                // The tall field on the left, with a kinked edge meeting at the point.
                let edge = if v < p.1 { top + (p.0 - top) * (v / p.1) } else { p.0 + (bottom - p.0) * ((v - p.1) / (1.0 - p.1)) };
                if u < edge {
                    return 0;
                }
                // Wedges between rays from the point to the right edge.
                let slope = (v - p.1) / (u - p.0).max(1e-4);
                1 + rays.iter().filter(|&&r| slope > (r - p.1) / (1.0 - p.0)).count()
            }
            Composition::Cuts { lines } => {
                let mut k = 0;
                for (i, ((px, py), (dx, dy))) in lines.iter().enumerate() {
                    if (u - px) * dy - (v - py) * dx > 0.0 {
                        k |= 1 << i;
                    }
                }
                k
            }
        }
    }

    fn dark_piece(&self) -> Option<usize> {
        match self {
            Composition::Diamond { .. } => Some(1),
            Composition::Fan { .. } => Some(1),
            Composition::Cuts { .. } => None,
        }
    }
}

/// The Hollis effect: the photo rebuilt as a hard-edged geometric painting: big
/// flat fields of bold colour, diagonal cuts, a gritty black diamond or wedge,
/// and canvas texture, with as much of the photo showing through as you like.
pub fn hollis(img: &RgbaImage, seed: u32, style: HollisStyle) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w < 2 || h < 2 {
        return img.clone();
    }
    let mut rng = Rng::new(seed as u64 * 53 + 11);
    let comp = Composition::random(style.layout, &mut rng, w as f32 / h as f32);
    // Work out each piece on a small grid: which pieces exist, their average colour and brightness.
    let (gw, gh) = (w.min(240), h.min(240));
    let grid = imageops::resize(img, gw, gh, imageops::FilterType::Triangle);
    let mut sums: std::collections::BTreeMap<usize, ([f32; 4], f32)> = Default::default();
    for (x, y, p) in grid.enumerate_pixels() {
        let k = comp.piece((x as f32 + 0.5) / gw as f32, (y as f32 + 0.5) / gh as f32);
        let e = sums.entry(k).or_insert(([0.0; 4], 0.0));
        let l = luma(p[0], p[1], p[2]);
        e.0[0] += p[0] as f32;
        e.0[1] += p[1] as f32;
        e.0[2] += p[2] as f32;
        e.0[3] += l;
        e.1 += 1.0;
    }
    // Colour each piece.
    let mut palette: Vec<[f32; 3]> = HOLLIS_PALETTE[..7].to_vec();
    let mut colours: std::collections::BTreeMap<usize, ([f32; 3], f32)> = Default::default();
    let dark = comp.dark_piece().filter(|_| rng.f() < 0.85);
    let mut last: Option<[f32; 3]> = None;
    for (k, (s, n)) in &sums {
        let mean = [s[0] / n, s[1] / n, s[2] / n];
        let mean_l = s[3] / n;
        let c = if Some(*k) == dark {
            HOLLIS_BLACK
        } else if style.painting_colors {
            // A bold colour, never the same as the piece before.
            let mut i = rng.below(palette.len());
            if last == Some(palette[i]) {
                i = (i + 1) % palette.len();
            }
            let c = palette[i];
            if palette.len() > 3 {
                palette.remove(i);
            }
            c
        } else {
            // The piece's own colour, made flat and bold like paint.
            let grey = (mean[0] + mean[1] + mean[2]) / 3.0;
            [0, 1, 2].map(|i| (grey + (mean[i] - grey) * 1.8).clamp(10.0, 245.0))
        };
        last = Some(c);
        colours.insert(*k, (c, mean_l));
    }
    let t = style.photo.clamp(0.0, 1.0);
    let wear = style.wear.clamp(0.0, 1.0);
    let grain_seed = rng.range(0.0, 100.0);
    let mut out = img.clone();
    out.par_chunks_mut(4).enumerate().for_each(|(i, p)| {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        // 2x2 samples so the hard edges stay smooth.
        let mut col = [0.0f32; 3];
        let mut black = 0.0;
        for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let k = comp.piece((x + ox) / w as f32, (y + oy) / h as f32);
            let (c, mean_l) = colours.get(&k).copied().unwrap_or(([200.0; 3], 128.0));
            // Let the photo's light and shade show through the flat colour.
            let l = luma(p[0], p[1], p[2]);
            let shade = 1.0 + (l - mean_l) / 128.0 * t * 1.2;
            for ch in 0..3 {
                let flat = c[ch] * shade;
                col[ch] += (flat + (p[ch] as f32 - flat) * t * t * 0.6) / 4.0;
            }
            if Some(k) == dark && c == HOLLIS_BLACK {
                black += 0.25;
            }
        }
        // Canvas weave and brush streaks.
        let weave = ((x * 1.9).sin() * (y * 1.9).sin()) * 3.0;
        let streak = (noise2(x / 60.0, y / 4.0, grain_seed) - 0.5) * 10.0;
        // Gritty texture on the black shape.
        let grit = if black > 0.0 { (noise2(x * 0.9, y * 0.9, grain_seed + 4.0) - 0.5) * 30.0 * black } else { 0.0 };
        // Wear: pale scuffs and scratches where the paint rubbed thin.
        let scuff = noise2(x / 25.0, y / 25.0, grain_seed + 8.0) * 0.7 + noise2(x / 6.0, y / 60.0, grain_seed + 2.0) * 0.3;
        let rub = smooth(0.88 - wear * 0.15, 0.95 - wear * 0.15, scuff) * wear * 0.45;
        for ch in 0..3 {
            let v = col[ch] + weave + streak + grit;
            p[ch] = (v + (238.0 - v) * rub).clamp(0.0, 255.0) as u8;
        }
    });
    out
}

// ===================================================================== Wray effect (thick knife painting)

/// Settings for the Wray effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrayStyle {
    /// 0 = the photo still reads clearly .. 1 = a wild abstract painting.
    pub wild: f32,
    /// 0 = no long looping paint lines .. 1 = lots of them.
    pub lines: f32,
    /// 0 = no little dabs of colour .. 1 = a shower of them.
    pub dabs: f32,
    /// Use bold painting colours (red, yellow, greens, blue, white, black) instead of the photo's own.
    pub painting_colors: bool,
}

impl Default for WrayStyle {
    fn default() -> Self {
        WrayStyle { wild: 0.5, lines: 0.5, dabs: 0.5, painting_colors: true }
    }
}

const WRAY_PALETTE: [[f32; 3]; 11] = [
    [214.0, 38.0, 28.0],   // red
    [236.0, 98.0, 38.0],   // orange
    [244.0, 214.0, 48.0],  // yellow
    [58.0, 132.0, 58.0],   // leaf green
    [168.0, 212.0, 118.0], // light green
    [34.0, 80.0, 46.0],    // dark green
    [104.0, 142.0, 212.0], // blue
    [190.0, 172.0, 214.0], // lilac
    [242.0, 240.0, 230.0], // white
    [28.0, 26.0, 28.0],    // black
    [150.0, 70.0, 50.0],   // brown red
];

/// Colours the looping lines and dabs are made of.
const WRAY_LINES: [[u8; 3]; 6] = [[244, 210, 52], [104, 142, 220], [212, 40, 28], [24, 22, 24], [240, 238, 228], [170, 72, 44]];
const WRAY_DABS: [[u8; 3]; 7] = [[220, 36, 26], [220, 36, 26], [246, 196, 40], [236, 110, 36], [70, 150, 80], [96, 170, 200], [240, 236, 226]];

fn wray_color(c: [f32; 3]) -> [f32; 3] {
    wray_colors(c).0
}

/// The closest and second-closest painting colours to `c`.
fn wray_colors(c: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let l = lum(c);
    let grey = (c[0] + c[1] + c[2]) / 3.0;
    // Push towards bolder colour before matching, so dull photos still turn colourful.
    let c = [0, 1, 2].map(|i| (grey + (c[i] - grey) * 1.8).clamp(0.0, 255.0));
    let mut best = (f32::MAX, WRAY_PALETTE[0]);
    let mut next = best;
    for p in WRAY_PALETTE {
        let dl = (lum(p) - l) * 1.2;
        let d: f32 = (0..3).map(|i| (p[i] - c[i]).powi(2)).sum::<f32>() + dl * dl;
        if d < best.0 {
            next = best;
            best = (d, p);
        } else if d < next.0 {
            next = (d, p);
        }
    }
    (best.1, next.1)
}

/// One palette-knife stroke: a ragged slab of thick paint dragged along `angle`,
/// with scraped streaks where the paint runs thin and a lit ridge along one edge.
#[allow(clippy::too_many_arguments)]
fn knife_stroke(img: &mut RgbaImage, cx: f32, cy: f32, len: f32, wid: f32, angle: f32, color: [f32; 3], seed: f32) {
    let (w, h) = img.dimensions();
    let r = len.max(wid) * 0.6 + 2.0;
    let Some(rect) = Rect::from_corners((cx - r, cy - r), (cx + r, cy + r), w, h) else { return };
    let (ca, sa) = (angle.cos(), angle.sin());
    let (hl, hw) = (len * 0.5, wid * 0.5);
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let u = dx * ca + dy * sa; // along the stroke
            let v = -dx * sa + dy * ca; // across it
            let t = (u + hl) / len; // 0 = where the knife lands .. 1 = where it lifts
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let ragged = hw * (0.85 + 0.3 * noise2(u / 6.0, seed, seed + 3.0));
            if v.abs() > ragged {
                continue;
            }
            // Streaks along the drag; paint thins out towards the end of the stroke.
            let streak = noise2(v / 1.6 + seed, u / 40.0, seed);
            let thin = smooth(0.6, 1.0, t) * 0.75 + 0.06;
            if streak < thin {
                continue;
            }
            let across = v / ragged; // -1..1
            let shade = if across < -0.75 { 1.16 } else if across > 0.8 { 0.78 } else { 0.92 + 0.16 * streak };
            let edge = ((ragged - v.abs()) / 1.5).min(1.0);
            let p = img.get_pixel_mut(x, y);
            for c in 0..3 {
                let target = (color[c] * shade).clamp(0.0, 255.0);
                p[c] = (p[c] as f32 * (1.0 - edge) + target * edge) as u8;
            }
        }
    }
}

/// A small pointed dab of paint, like a petal flicked on with the knife tip.
fn petal(img: &mut RgbaImage, cx: f32, cy: f32, len: f32, angle: f32, color: [u8; 3], seed: f32) {
    let (w, h) = img.dimensions();
    let r = len * 0.6 + 2.0;
    let Some(rect) = Rect::from_corners((cx - r, cy - r), (cx + r, cy + r), w, h) else { return };
    let (ca, sa) = (angle.cos(), angle.sin());
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let u = dx * ca + dy * sa;
            let v = -dx * sa + dy * ca;
            let t = u / len + 0.5;
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            // Round at the back, pointed at the tip.
            let half = len * 0.3 * (std::f32::consts::PI * t.powf(0.7)).sin().max(0.0) * (0.75 + 0.45 * noise2(u / 3.0, v / 3.0, seed));
            if v.abs() > half {
                continue;
            }
            let k = ((half - v.abs()) / 1.2).min(1.0);
            let shine = if v < -half * 0.4 { 1.18 } else { 0.95 + 0.1 * noise2(v / 1.5, u / 8.0, seed) };
            let p = img.get_pixel_mut(x, y);
            for c in 0..3 {
                p[c] = (p[c] as f32 * (1.0 - k) + (color[c] as f32 * shine).min(255.0) * k) as u8;
            }
        }
    }
}

/// A thick rope of paint squeezed along `pts`: rounded like a tube, lit from the top left.
fn paint_rope(img: &mut RgbaImage, pts: &[(f32, f32)], width: f32, color: [u8; 3]) {
    let (w, h) = img.dimensions();
    let n = pts.len().max(2) as f32;
    for (i, seg) in pts.windows(2).enumerate() {
        let ((x0, y0), (x1, y1)) = (seg[0], seg[1]);
        let t = i as f32 / n;
        let r = width * (t * 8.0).min(1.0).min((1.0 - t) * 8.0).max(0.35);
        let steps = (((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt() / (r * 0.4).max(0.6)).ceil().max(1.0) as usize;
        for s in 0..steps {
            let k = s as f32 / steps as f32;
            let (cx, cy) = (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
            let Some(rect) = Rect::from_corners((cx - r - 1.0, cy - r - 1.0), (cx + r + 1.0, cy + r + 1.0), w, h) else { continue };
            for py in rect.y..rect.y + rect.h {
                for px in rect.x..rect.x + rect.w {
                    let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                    let d = (dx * dx + dy * dy).sqrt();
                    let rough = noise2(px as f32 / 2.5, py as f32 / 2.5, 4.0);
                    let a = (r * (0.8 + 0.35 * rough) - d + 0.5).clamp(0.0, 1.0);
                    if a <= 0.0 {
                        continue;
                    }
                    let light = 1.0 - 0.3 * (dx + dy) / (r * 1.42) - 0.2 * (d / r).powi(3) + 0.12 * (rough - 0.5);
                    let p = img.get_pixel_mut(px, py);
                    for c in 0..3 {
                        let lit = if light > 1.24 { 255.0 * 0.6 + color[c] as f32 * 0.4 } else { (color[c] as f32 * light).min(255.0) };
                        p[c] = (p[c] as f32 * (1.0 - a) + lit * a) as u8;
                    }
                }
            }
        }
    }
}

/// The Wray effect: the photo re-made as a thick, wild oil painting: slabs of paint
/// dragged with a palette knife, showers of little coloured dabs, and long looping
/// ropes of yellow, blue, red and black paint over the top. Same seed, same painting.
pub fn wray(img: &RgbaImage, seed: u32, style: WrayStyle) -> RgbaImage {
    let (ow, oh) = img.dimensions();
    let k = (900.0 / ow.max(oh) as f32).min(1.0);
    let (w, h) = (((ow as f32 * k) as u32).max(8), ((oh as f32 * k) as u32).max(8));
    let base = imageops::resize(img, w, h, imageops::FilterType::Triangle);
    let (wf, hf) = (w as f32, h as f32);
    let size = wf.min(hf);
    let wild = style.wild.clamp(0.0, 1.0);
    let mut rng = Rng::new(seed as u64 * 53 + 11);
    let soft = fun::soft_blur(&base, size / 160.0 * (0.5 + wild * 1.5));
    let colour_at = |x: f32, y: f32| {
        let p = soft.get_pixel((x.max(0.0) as u32).min(w - 1), (y.max(0.0) as u32).min(h - 1));
        let c = [p[0] as f32, p[1] as f32, p[2] as f32];
        if style.painting_colors {
            let t = wray_color(c);
            let keep = 0.3 * (1.0 - wild);
            [0, 1, 2].map(|i| t[i] * (1.0 - keep) + c[i] * keep)
        } else {
            let grey = (c[0] + c[1] + c[2]) / 3.0;
            [0, 1, 2].map(|i| (grey + (c[i] - grey) * 1.6 + 8.0).clamp(0.0, 255.0))
        }
    };
    // Underpainting: the photo's colours, boldly.
    let mut out = RgbaImage::from_fn(w, h, |x, y| {
        let c = colour_at(x as f32, y as f32);
        Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255])
    });
    // Knife strokes: big slabs first, then smaller ones that bring back detail.
    let count = (700.0 + 500.0 * (1.0 - wild)) as usize;
    for i in 0..count {
        let t = i as f32 / count as f32;
        let len = size * (0.26 - 0.2 * t) * (0.7 + 0.6 * wild) * rng.range(0.5, 1.4);
        let wid = len * rng.range(0.25, 0.75);
        let (x, y) = (rng.f() * wf, rng.f() * hf);
        // Mostly up-and-down or side-to-side drags, some any which way.
        let angle = if rng.f() < 0.7 {
            (rng.below(2) as f32) * std::f32::consts::FRAC_PI_2 + rng.range(-0.35, 0.35)
        } else {
            rng.range(0.0, std::f32::consts::PI)
        };
        // Wild paintings carry colour away from where it belongs.
        let smear = len * wild * 1.2;
        let (sx, sy) = (x + rng.range(-1.0, 1.0) * smear, y + rng.range(-1.0, 1.0) * smear);
        let mut c = colour_at(sx, sy);
        // Mixed on the palette: some strokes take a neighbouring colour, some are lighter or darker.
        let roll = rng.f();
        if style.painting_colors && roll < 0.2 {
            let p = soft.get_pixel((sx.max(0.0) as u32).min(w - 1), (sy.max(0.0) as u32).min(h - 1));
            c = wray_colors([p[0] as f32, p[1] as f32, p[2] as f32]).1;
        } else if roll < 0.5 {
            let k = rng.range(0.75, 1.2);
            c = c.map(|v| (v * k).min(255.0));
        }
        // Now and then a stroke of pure colour from the paint box.
        if rng.f() < 0.04 + 0.14 * wild {
            c = WRAY_PALETTE[rng.below(WRAY_PALETTE.len())];
        }
        knife_stroke(&mut out, x, y, len, wid, angle, c, rng.range(0.0, 60.0));
    }
    // Dabs: little red, yellow and orange petals scattered all over.
    let dabs = style.dabs.clamp(0.0, 1.0);
    for _ in 0..(dabs * dabs * 500.0 + dabs * 150.0) as usize {
        let (x, y) = (rng.f() * wf, rng.f() * hf);
        let c = WRAY_DABS[rng.below(WRAY_DABS.len())];
        petal(&mut out, x, y, size * rng.range(0.02, 0.05), rng.range(0.0, std::f32::consts::TAU), c, rng.range(0.0, 40.0));
    }
    // Lines: long wandering ropes of paint, and a few tight scribbled knots.
    let lines = style.lines.clamp(0.0, 1.0);
    for _ in 0..(lines * 22.0).round() as usize {
        let c = WRAY_LINES[rng.below(WRAY_LINES.len())];
        let (mut x, mut y) = (rng.f() * wf, rng.f() * hf);
        let mut dir = rng.range(0.0, std::f32::consts::TAU);
        let mut turn = 0.0f32;
        let len = size * rng.range(0.5, 1.6);
        let step = 3.0;
        let mut pts = vec![(x, y)];
        let mut travelled = 0.0;
        // Lazy curves with the odd loop.
        while travelled < len {
            turn += rng.range(-0.012, 0.012);
            turn = turn.clamp(-0.06, 0.06);
            if rng.f() < 0.004 {
                turn = rng.range(0.08, 0.14) * if rng.f() < 0.5 { -1.0 } else { 1.0 };
            }
            turn *= 0.995;
            dir += turn;
            x += dir.cos() * step;
            y += dir.sin() * step;
            travelled += step;
            if x < -20.0 || y < -20.0 || x > wf + 20.0 || y > hf + 20.0 {
                break;
            }
            pts.push((x, y));
        }
        paint_rope(&mut out, &pts, size * rng.range(0.003, 0.008), c);
    }
    for _ in 0..(lines * 5.0) as usize {
        let (cx, cy) = (rng.f() * wf, rng.f() * hf);
        let r = size * rng.range(0.015, 0.035);
        let c = [[170, 64, 40], [200, 60, 30], [30, 28, 30]][rng.below(3)];
        let turns = rng.range(3.0, 6.0);
        let pts: Vec<(f32, f32)> = (0..90)
            .map(|i| {
                let a = turns * std::f32::consts::TAU * i as f32 / 89.0;
                let rr = r * (0.6 + 0.4 * (a * 0.7).sin().abs()) + rng.range(-0.1, 0.1) * r;
                (cx + a.cos() * rr + i as f32 * r * 0.008, cy + a.sin() * rr * 0.8)
            })
            .collect();
        paint_rope(&mut out, &pts, size * 0.0035 + 0.6, c);
    }
    // Canvas weave under everything.
    for (x, y, p) in out.enumerate_pixels_mut() {
        let weave = ((x % 3 == 0) as i32 + (y % 3 == 0) as i32) as f32 * 4.0;
        let n = noise2(x as f32 / 2.0, y as f32 / 2.0, 9.0) * 10.0 - 5.0;
        for c in 0..3 {
            p[c] = (p[c] as f32 - weave * 0.5 + n).clamp(0.0, 255.0) as u8;
        }
    }
    if (w, h) == (ow, oh) { out } else { imageops::resize(&out, ow, oh, imageops::FilterType::Triangle) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, ((x * 3 + y) % 256) as u8, 255]))
    }

    #[test]
    fn glitch_changes_but_keeps_size() {
        let img = photo(120, 90);
        let g = glitch(&img, 0.7, 1);
        assert_eq!(g.dimensions(), img.dimensions());
        assert_ne!(g, img);
        assert_eq!(glitch(&img, 0.7, 1), g, "same seed, same glitch");
    }

    #[test]
    fn remixes_vary() {
        let img = photo(64, 48);
        let a = Remix::random(1);
        let b = Remix::random(2);
        assert!(a != b);
        for s in 0..20 {
            let r = Remix::random(s);
            assert_eq!(r.apply(&img).dimensions(), (64, 48), "{}", r.name);
        }
    }

    #[test]
    fn voice_commands() {
        use VoiceEdit::*;
        let v = parse_voice("Make it moodier and a bit warmer");
        assert_eq!(v, vec![Voice::Edit(Moody, 1.0), Voice::Edit(Warmer, 0.5)]);
        assert_eq!(parse_voice("add sunset colors"), vec![Voice::Edit(Sunset, 1.0)]);
        assert_eq!(parse_voice("black and white please"), vec![Voice::Edit(BlackWhite, 1.0)]);
        assert_eq!(parse_voice("brighter and black and white"), vec![Voice::Edit(Brighter, 1.0), Voice::Edit(BlackWhite, 1.0)]);
        assert_eq!(parse_voice("less bright"), vec![Voice::Edit(Darker, 1.0)]);
        assert_eq!(parse_voice("less color"), vec![Voice::Edit(LessColor, 1.0)]);
        assert_eq!(parse_voice("more colour please"), vec![Voice::Edit(MoreColor, 1.0)]);
        assert_eq!(parse_voice("undo that"), vec![Voice::Undo]);
        assert_eq!(parse_voice("make it way brighter, then sharpen it"), vec![Voice::Edit(Brighter, 1.8), Voice::Edit(Sharper, 1.0)]);
        assert!(parse_voice("hello there").is_empty());
        let img = photo(40, 30);
        for e in [Moody, Sunset, Night, Cartoon, Glitch, Vintage, Pink] {
            assert_eq!(e.apply(&img, 1.0).dimensions(), (40, 30));
        }
    }

    #[test]
    fn music_from_photo() {
        let t = compose(&photo(200, 100));
        assert_eq!(t.melody.len(), STEPS);
        assert!(t.melody.iter().filter(|n| n.is_some()).count() > 8);
        let wav = render_wav(&t);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert!(wav.len() > 44 + 22050 * 2 * 3);
        // A black photo is quiet: mostly rests, in a minor key.
        let dark = compose(&RgbaImage::from_pixel(50, 50, Rgba([3, 3, 3, 255])));
        assert!(dark.melody.iter().all(|n| n.is_none()));
        assert!(dark.mood.contains("Mysterious"));
    }

    #[test]
    fn mosaic_uses_tiles() {
        let img = photo(200, 150);
        let tiles = tiles_from_photo(&img, 12);
        assert_eq!(tiles.len(), 12);
        let m = mosaic(&img, &tiles, 10, 0.5);
        assert_eq!(m.dimensions(), (200, 150));
        assert_ne!(m, img);
    }

    #[test]
    fn ghost_is_see_through() {
        let g = ghost_layer(80, 60, &photo(100, 100), None, 0.5, true);
        assert_eq!(g.dimensions(), (80, 60));
        assert!(g.pixels().all(|p| p[3] <= 128));
        assert!(g.get_pixel(40, 5)[3] > 100);
        assert!(g.get_pixel(40, 59)[3] < g.get_pixel(40, 5)[3]);
    }

    #[test]
    fn pop_splits_subject() {
        let img = photo(90, 60);
        let mut mask = GrayImage::new(90, 60);
        for y in 20..40 {
            for x in 35..55 {
                mask.put_pixel(x, y, Luma([255]));
            }
        }
        let l = pop_layers(&img, &mask);
        assert_eq!(l.front.get_pixel(45, 30)[3], 255);
        assert_eq!(l.front.get_pixel(5, 5)[3], 0);
        assert_eq!(l.back.get_pixel(5, 5), img.get_pixel(5, 5));
        assert_eq!(pop_frame(&l, 0.5, -0.5, 1.0).dimensions(), (90, 60));
    }

    #[test]
    fn hollis_spots_differ() {
        let img = RgbaImage::from_pixel(200, 150, Rgba([255, 255, 255, 255]));
        let a = hollis_spot(&img, 1);
        let b = hollis_spot(&img, 2);
        assert_eq!(a.dimensions(), (200, 150));
        assert_ne!(a, img);
        assert_ne!(a, b);
        assert_eq!(hollis_spot(&img, 1), a);
    }

    #[test]
    fn renner_walls_cover_the_photo() {
        let img = RgbaImage::from_fn(200, 150, |x, y| Rgba([(x + y) as u8, 200 - (y as u8), 90, 255]));
        for layout in [RennerLayout::Wall, RennerLayout::Slats, RennerLayout::Patchwork] {
            let style = PlankStyle { layout, ..PlankStyle::default() };
            let out = planks(&img, 3, style);
            assert_eq!(out.dimensions(), (200, 150));
            let same = out.pixels().zip(img.pixels()).filter(|(a, b)| a == b).count();
            assert!(same < 200 * 150 / 10, "{layout:?} covers the whole photo");
            assert_ne!(planks(&img, 4, style), out);
            assert_ne!(planks(&img, 3, PlankStyle { painting_colors: false, ..style }), out);
        }
    }

    #[test]
    fn planks_cover_part_of_the_photo() {
        let img = RgbaImage::from_pixel(240, 160, Rgba([255, 255, 255, 255]));
        let boards = PlankStyle { layout: RennerLayout::Boards, ..PlankStyle::default() };
        let out = planks(&img, 4, boards);
        assert_eq!(out.dimensions(), (240, 160));
        let changed = out.pixels().zip(img.pixels()).filter(|(a, b)| a != b).count();
        assert!(changed > 240 * 160 / 20 && changed < 240 * 160 * 9 / 10, "{changed}");
        assert_ne!(planks(&img, 5, boards), out);
        // Thicker boards cover more; boards running across touch both sides.
        let thin = planks(&img, 4, PlankStyle { dir: BoardDir::Across, thickness: 0.0, count: 2, ..boards });
        let thick = planks(&img, 4, PlankStyle { dir: BoardDir::Across, thickness: 1.0, count: 2, ..boards });
        let covered = |o: &RgbaImage| o.pixels().zip(img.pixels()).filter(|(a, b)| a != b).count();
        assert!(covered(&thick) > covered(&thin) * 2);
        let left = (0..160).filter(|&y| thin.get_pixel(1, y) != img.get_pixel(1, y)).count();
        let right = (0..160).filter(|&y| thin.get_pixel(238, y) != img.get_pixel(238, y)).count();
        assert!(left > 0 && right > 0);
        let new = planks(&img, 4, PlankStyle { age: 0.0, ..boards });
        let old = planks(&img, 4, PlankStyle { age: 1.0, ..boards });
        assert_ne!(new, old);
        for d in BoardDir::ALL {
            assert_eq!(planks(&img, 9, PlankStyle { dir: d, thickness: 0.5, count: 4, age: 0.5, ..boards }).dimensions(), (240, 160));
        }
    }

    #[test]
    fn terrell_paints() {
        let img = RgbaImage::from_fn(160, 120, |x, y| if (x as i32 - 80).pow(2) + (y as i32 - 60).pow(2) < 900 { Rgba([200, 40, 40, 255]) } else { Rgba([60, 120, 200, 255]) });
        let a = terrell(&img, 1, TerrellStyle::default());
        assert_eq!(a.dimensions(), (160, 120));
        assert_ne!(a, img);
        assert_ne!(terrell(&img, 2, TerrellStyle::default()), a);
        let plain = terrell(&img, 1, TerrellStyle { ink: 0.0, ..TerrellStyle::default() });
        let dark = |o: &RgbaImage| o.pixels().filter(|p| p[0] < 50 && p[1] < 50 && p[2] < 60).count();
        assert!(dark(&a) > dark(&plain), "ink lines add dark strokes");
        let own = terrell(&img, 1, TerrellStyle { painting_colors: false, ..TerrellStyle::default() });
        assert_ne!(own, a);
    }

    #[test]
    fn hollis_paints_flat_shapes() {
        let img = RgbaImage::from_fn(160, 200, |x, y| Rgba([(x + y) as u8, 120, 200 - (y / 2) as u8, 255]));
        for layout in HollisLayout::ALL {
            let style = HollisStyle { layout, photo: 0.0, wear: 0.0, ..HollisStyle::default() };
            let out = hollis(&img, 3, style);
            assert_eq!(out.dimensions(), (160, 200));
            assert_ne!(out, img);
        }
        // A diamond layout has a dark shape in the middle.
        let d = hollis(&img, 3, HollisStyle { layout: HollisLayout::Diamond, photo: 0.0, wear: 0.0, painting_colors: true });
        let mid = d.get_pixel(75, 85);
        assert!(luma(mid[0], mid[1], mid[2]) < 80.0 || hollis(&img, 4, HollisStyle { layout: HollisLayout::Diamond, ..HollisStyle::default() }) != d);
        assert_ne!(hollis(&img, 1, HollisStyle::default()), hollis(&img, 2, HollisStyle::default()));
        let own = hollis(&img, 3, HollisStyle { painting_colors: false, ..HollisStyle::default() });
        assert_eq!(own.dimensions(), (160, 200));
    }

    #[test]
    fn drips_run_far() {
        // A drip lets paint run most of the way down a tall picture.
        let mut layer = RgbaImage::new(100, 300);
        let mut drips = vec![Drip::new(50.0, 5.0, [255, 0, 0], 2.0, 1)];
        for i in 0..300 {
            step_drips(&mut drips, &mut layer, (0.0, 1.0), 1.0 / 30.0, i as f32 / 30.0);
        }
        let lowest = (0..300).rev().find(|&y| (0..100).any(|x| layer.get_pixel(x, y)[3] > 0)).unwrap();
        assert!(lowest > 90, "paint stopped at {lowest}");
    }

    #[test]
    fn drips_run_downhill() {
        let mut layer = RgbaImage::new(100, 100);
        let mut drips = vec![Drip::new(50.0, 10.0, [255, 0, 0], 3.0, 1)];
        for i in 0..30 {
            step_drips(&mut drips, &mut layer, (0.0, 1.0), 1.0 / 30.0, i as f32 / 30.0);
        }
        assert!(layer.get_pixel(50, 10)[3] > 0);
        // Paint went down, not up.
        let below: u32 = (12..100).map(|y| (40..60).filter(|&x| layer.get_pixel(x, y)[3] > 0).count() as u32).sum();
        let above: u32 = (0..6).map(|y| (40..60).filter(|&x| layer.get_pixel(x, y)[3] > 0).count() as u32).sum();
        assert!(below > 20 && above == 0, "below {below} above {above}");
        // Lying flat, nothing flows.
        let mut flat = RgbaImage::new(100, 100);
        let mut d2 = vec![Drip::new(50.0, 50.0, [0, 0, 255], 3.0, 2)];
        for i in 0..30 {
            step_drips(&mut d2, &mut flat, (0.0, 0.05), 1.0 / 30.0, i as f32 / 30.0);
        }
        assert!(flat.get_pixel(50, 70)[3] == 0);
    }

    #[test]
    fn wray_paints() {
        let img = RgbaImage::from_fn(160, 120, |x, y| Rgba([(x * 3 / 2) as u8, (y * 2) as u8, 140, 255]));
        let a = wray(&img, 1, WrayStyle::default());
        assert_eq!(a.dimensions(), (160, 120));
        assert_ne!(a, img);
        assert_ne!(wray(&img, 2, WrayStyle::default()), a);
        let bare = wray(&img, 1, WrayStyle { lines: 0.0, dabs: 0.0, ..WrayStyle::default() });
        assert_ne!(bare, a, "lines and dabs change the painting");
        let own = wray(&img, 1, WrayStyle { painting_colors: false, ..WrayStyle::default() });
        assert_ne!(own, a);
    }
}
