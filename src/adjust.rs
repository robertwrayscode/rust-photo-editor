//! Image adjustments and filters. Every function is pure: it takes an image
//! and returns a new one, so they are easy to preview, undo and test.

use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;

/// Apply `f` to every pixel's RGB (0..=1), in parallel. Alpha is kept.
pub(crate) fn map_rgb(img: &RgbaImage, f: impl Fn([f32; 3]) -> [f32; 3] + Sync) -> RgbaImage {
    let mut out = img.clone();
    out.par_chunks_mut(4).for_each(|p| {
        let rgb = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
        let r = f(rgb);
        for c in 0..3 {
            p[c] = (r[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    out
}

pub(crate) fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

pub fn rgb_to_hsl(c: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let l = (max + min) / 2.0;
    if max == min {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == c[0] {
        (c[1] - c[2]) / d + if c[1] < c[2] { 6.0 } else { 0.0 }
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    [h / 6.0, s, l]
}

pub fn hsl_to_rgb(hsl: [f32; 3]) -> [f32; 3] {
    let [h, s, l] = hsl;
    if s == 0.0 {
        return [l, l, l];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)]
}

// ---------------- adjustments ----------------

/// `brightness` and `contrast` in -100..=100.
pub fn brightness_contrast(img: &RgbaImage, brightness: f32, contrast: f32) -> RgbaImage {
    let b = brightness / 200.0;
    let k = (contrast / 100.0 + 1.0).powi(2);
    map_rgb(img, |c| c.map(|v| (v + b - 0.5) * k + 0.5))
}

/// `hue` in degrees (-180..=180), `saturation` and `lightness` in -100..=100.
pub fn hue_saturation(img: &RgbaImage, hue: f32, saturation: f32, lightness: f32) -> RgbaImage {
    map_rgb(img, |c| {
        let [h, s, l] = rgb_to_hsl(c);
        let s = (s * (1.0 + saturation / 100.0)).clamp(0.0, 1.0);
        let l = if lightness >= 0.0 {
            l + (1.0 - l) * lightness / 100.0
        } else {
            l * (1.0 + lightness / 100.0)
        };
        hsl_to_rgb([h + hue / 360.0, s, l])
    })
}

/// Classic levels: input black/white points and gamma, then output range. All 0..=255 except gamma.
pub fn levels(img: &RgbaImage, in_black: f32, in_white: f32, gamma: f32, out_black: f32, out_white: f32) -> RgbaImage {
    let lut = levels_lut(in_black, in_white, gamma, out_black, out_white);
    apply_lut(img, &[lut, lut, lut])
}

fn levels_lut(in_black: f32, in_white: f32, gamma: f32, out_black: f32, out_white: f32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    let range = (in_white - in_black).max(1.0);
    for (i, v) in lut.iter_mut().enumerate() {
        let t = ((i as f32 - in_black) / range).clamp(0.0, 1.0).powf(1.0 / gamma.max(0.01));
        *v = (out_black + t * (out_white - out_black)).round().clamp(0.0, 255.0) as u8;
    }
    lut
}

fn apply_lut(img: &RgbaImage, luts: &[[u8; 256]; 3]) -> RgbaImage {
    let mut out = img.clone();
    out.par_chunks_mut(4).for_each(|p| {
        for c in 0..3 {
            p[c] = luts[c][p[c] as usize];
        }
    });
    out
}

/// Exposure in stops (-5..=5).
pub fn exposure(img: &RgbaImage, stops: f32) -> RgbaImage {
    let k = 2f32.powf(stops);
    map_rgb(img, |c| c.map(|v| srgb_encode(srgb_decode(v) * k)))
}

fn srgb_decode(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn srgb_encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// Warm/cool (`temperature`) and green/magenta (`tint`), both -100..=100.
pub fn temperature_tint(img: &RgbaImage, temperature: f32, tint: f32) -> RgbaImage {
    let t = temperature / 100.0 * 0.15;
    let g = tint / 100.0 * 0.15;
    map_rgb(img, |c| [c[0] + t, c[1] - g, c[2] - t])
}

/// Boosts muted colours more than already-saturated ones. -100..=100.
pub fn vibrance(img: &RgbaImage, amount: f32) -> RgbaImage {
    let a = amount / 100.0;
    map_rgb(img, |c| {
        let max = c[0].max(c[1]).max(c[2]);
        let avg = (c[0] + c[1] + c[2]) / 3.0;
        let k = a * (1.0 - (max - avg).abs() * 3.0).max(0.0) * 1.5;
        c.map(|v| v + (v - avg) * k)
    })
}

pub fn invert(img: &RgbaImage) -> RgbaImage {
    map_rgb(img, |c| c.map(|v| 1.0 - v))
}

pub fn grayscale(img: &RgbaImage) -> RgbaImage {
    map_rgb(img, |c| {
        let l = luma(c);
        [l, l, l]
    })
}

pub fn sepia(img: &RgbaImage) -> RgbaImage {
    map_rgb(img, |[r, g, b]| {
        [
            0.393 * r + 0.769 * g + 0.189 * b,
            0.349 * r + 0.686 * g + 0.168 * b,
            0.272 * r + 0.534 * g + 0.131 * b,
        ]
    })
}

/// `level` 0..=255.
pub fn threshold(img: &RgbaImage, level: f32) -> RgbaImage {
    let t = level / 255.0;
    map_rgb(img, |c| {
        let v = if luma(c) >= t { 1.0 } else { 0.0 };
        [v, v, v]
    })
}

pub fn posterize(img: &RgbaImage, levels: u32) -> RgbaImage {
    let n = levels.clamp(2, 255) as f32 - 1.0;
    map_rgb(img, |c| c.map(|v| (v * n).round() / n))
}

/// Stretch each channel so its darkest 0.5% becomes black and brightest 0.5% white.
pub fn auto_levels(img: &RgbaImage) -> RgbaImage {
    let mut hist = [[0u32; 256]; 3];
    let mut total = 0u32;
    for p in img.pixels().filter(|p| p[3] > 0) {
        for c in 0..3 {
            hist[c][p[c] as usize] += 1;
        }
        total += 1;
    }
    if total == 0 {
        return img.clone();
    }
    let clip = (total as f32 * 0.005) as u32;
    let mut luts = [[0u8; 256]; 3];
    for c in 0..3 {
        let (mut lo, mut hi, mut acc) = (0usize, 255usize, 0u32);
        for (i, &n) in hist[c].iter().enumerate() {
            acc += n;
            if acc > clip {
                lo = i;
                break;
            }
        }
        acc = 0;
        for i in (0..256).rev() {
            acc += hist[c][i];
            if acc > clip {
                hi = i;
                break;
            }
        }
        luts[c] = if hi > lo { levels_lut(lo as f32, hi as f32, 1.0, 0.0, 255.0) } else { std::array::from_fn(|i| i as u8) };
    }
    apply_lut(img, &luts)
}

/// One-click enhance: auto levels, a touch of vibrance and light sharpening.
pub fn auto_enhance(img: &RgbaImage) -> RgbaImage {
    let a = auto_levels(img);
    let v = vibrance(&a, 25.0);
    unsharp_mask(&v, 1.0, 0.4, 2)
}

// ---------------- filters ----------------

pub fn gaussian_blur(img: &RgbaImage, sigma: f32) -> RgbaImage {
    if sigma <= 0.05 {
        return img.clone();
    }
    imageops::blur(img, sigma)
}

/// Unsharp mask. `amount` 0..=5, `threshold` 0..=255.
pub fn unsharp_mask(img: &RgbaImage, sigma: f32, amount: f32, threshold: u8) -> RgbaImage {
    let blurred = gaussian_blur(img, sigma);
    let mut out = img.clone();
    out.par_chunks_mut(4).zip(blurred.par_chunks(4)).for_each(|(p, b)| {
        for c in 0..3 {
            let diff = p[c] as f32 - b[c] as f32;
            if diff.abs() >= threshold as f32 {
                p[c] = (p[c] as f32 + diff * amount).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

fn convolve3(img: &RgbaImage, k: [f32; 9], bias: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let mut out = img.clone();
    let src = img.as_raw();
    out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w as usize {
            let mut acc = [0f32; 3];
            for ky in 0..3 {
                for kx in 0..3 {
                    let sx = (x as i64 + kx as i64 - 1).clamp(0, w as i64 - 1) as usize;
                    let sy = (y as i64 + ky as i64 - 1).clamp(0, h as i64 - 1) as usize;
                    let i = (sy * w as usize + sx) * 4;
                    for c in 0..3 {
                        acc[c] += src[i + c] as f32 * k[ky * 3 + kx];
                    }
                }
            }
            for c in 0..3 {
                row[x * 4 + c] = (acc[c] + bias).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

pub fn edge_detect(img: &RgbaImage) -> RgbaImage {
    convolve3(img, [-1., -1., -1., -1., 8., -1., -1., -1., -1.], 0.0)
}

pub fn emboss(img: &RgbaImage) -> RgbaImage {
    grayscale(&convolve3(img, [-2., -1., 0., -1., 1., 1., 0., 1., 2.], 0.0))
}

/// Add monochrome noise. `amount` 0..=100.
pub fn add_noise(img: &RgbaImage, amount: f32, seed: u32) -> RgbaImage {
    let a = amount / 100.0 * 0.5;
    let w = img.width();
    let mut out = img.clone();
    out.par_chunks_mut(4).enumerate().for_each(|(i, p)| {
        let n = (hash(i as u32 ^ seed.wrapping_mul(0x9E37_79B9), w) - 0.5) * 2.0 * a * 255.0;
        for c in 0..3 {
            p[c] = (p[c] as f32 + n).round().clamp(0.0, 255.0) as u8;
        }
    });
    out
}

pub(crate) fn hash(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(747_796_405).wrapping_add(salt.wrapping_mul(2_891_336_453));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

pub fn pixelate(img: &RgbaImage, size: u32) -> RgbaImage {
    let size = size.max(1);
    let (w, h) = img.dimensions();
    let mut out = img.clone();
    for by in (0..h).step_by(size as usize) {
        for bx in (0..w).step_by(size as usize) {
            let (bw, bh) = (size.min(w - bx), size.min(h - by));
            let mut acc = [0u64; 4];
            for y in by..by + bh {
                for x in bx..bx + bw {
                    let p = img.get_pixel(x, y);
                    for c in 0..4 {
                        acc[c] += p[c] as u64;
                    }
                }
            }
            let n = (bw * bh) as u64;
            let avg = Rgba(acc.map(|v| (v / n) as u8));
            for y in by..by + bh {
                for x in bx..bx + bw {
                    out.put_pixel(x, y, avg);
                }
            }
        }
    }
    out
}

/// Darken the corners. `amount` -100..=100 (negative lightens).
pub fn vignette(img: &RgbaImage, amount: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let maxd = (cx * cx + cy * cy).sqrt();
    let a = amount / 100.0;
    let mut out = img.clone();
    out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w as usize {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = ((dx * dx + dy * dy).sqrt() / maxd).powi(2);
            let k = 1.0 - a * d;
            for c in 0..3 {
                let i = x * 4 + c;
                row[i] = if a >= 0.0 {
                    (row[i] as f32 * k).round().clamp(0.0, 255.0) as u8
                } else {
                    (255.0 - (255.0 - row[i] as f32) * (1.0 + a * d)).round().clamp(0.0, 255.0) as u8
                };
            }
        }
    });
    out
}

/// A parameterised adjustment, used by the live-preview dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum Adjustment {
    BrightnessContrast { brightness: f32, contrast: f32 },
    HueSaturation { hue: f32, saturation: f32, lightness: f32 },
    Levels { in_black: f32, in_white: f32, gamma: f32, out_black: f32, out_white: f32 },
    Exposure { stops: f32 },
    TemperatureTint { temperature: f32, tint: f32 },
    Vibrance { amount: f32 },
    Threshold { level: f32 },
    Posterize { levels: u32 },
    GaussianBlur { sigma: f32 },
    UnsharpMask { sigma: f32, amount: f32, threshold: u8 },
    Noise { amount: f32 },
    Pixelate { size: u32 },
    Vignette { amount: f32 },
}

impl Adjustment {
    pub fn name(&self) -> &'static str {
        match self {
            Adjustment::BrightnessContrast { .. } => "Brightness/Contrast",
            Adjustment::HueSaturation { .. } => "Hue/Saturation",
            Adjustment::Levels { .. } => "Levels",
            Adjustment::Exposure { .. } => "Exposure",
            Adjustment::TemperatureTint { .. } => "Temperature/Tint",
            Adjustment::Vibrance { .. } => "Vibrance",
            Adjustment::Threshold { .. } => "Threshold",
            Adjustment::Posterize { .. } => "Posterize",
            Adjustment::GaussianBlur { .. } => "Gaussian Blur",
            Adjustment::UnsharpMask { .. } => "Unsharp Mask",
            Adjustment::Noise { .. } => "Add Noise",
            Adjustment::Pixelate { .. } => "Pixelate",
            Adjustment::Vignette { .. } => "Vignette",
        }
    }

    pub fn apply(&self, img: &RgbaImage) -> RgbaImage {
        match *self {
            Adjustment::BrightnessContrast { brightness, contrast } => brightness_contrast(img, brightness, contrast),
            Adjustment::HueSaturation { hue, saturation, lightness } => hue_saturation(img, hue, saturation, lightness),
            Adjustment::Levels { in_black, in_white, gamma, out_black, out_white } => {
                levels(img, in_black, in_white, gamma, out_black, out_white)
            }
            Adjustment::Exposure { stops } => exposure(img, stops),
            Adjustment::TemperatureTint { temperature, tint } => temperature_tint(img, temperature, tint),
            Adjustment::Vibrance { amount } => vibrance(img, amount),
            Adjustment::Threshold { level } => threshold(img, level),
            Adjustment::Posterize { levels } => posterize(img, levels),
            Adjustment::GaussianBlur { sigma } => gaussian_blur(img, sigma),
            Adjustment::UnsharpMask { sigma, amount, threshold } => unsharp_mask(img, sigma, amount, threshold),
            Adjustment::Noise { amount } => add_noise(img, amount, 1),
            Adjustment::Pixelate { size } => pixelate(img, size),
            Adjustment::Vignette { amount } => vignette(img, amount),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(r: u8, g: u8, b: u8) -> RgbaImage {
        RgbaImage::from_pixel(1, 1, Rgba([r, g, b, 255]))
    }

    #[test]
    fn hsl_roundtrip() {
        for c in [[0.2, 0.4, 0.9], [1.0, 0.0, 0.0], [0.5, 0.5, 0.5], [0.1, 0.8, 0.3]] {
            let back = hsl_to_rgb(rgb_to_hsl(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-4, "{c:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn neutral_adjustments_are_identity() {
        let img = px(12, 130, 240);
        assert_eq!(brightness_contrast(&img, 0.0, 0.0), img);
        assert_eq!(hue_saturation(&img, 0.0, 0.0, 0.0), img);
        assert_eq!(levels(&img, 0.0, 255.0, 1.0, 0.0, 255.0), img);
        assert_eq!(exposure(&img, 0.0), img);
    }

    #[test]
    fn invert_and_grayscale() {
        assert_eq!(*invert(&px(0, 100, 255)).get_pixel(0, 0), Rgba([255, 155, 0, 255]));
        let g = grayscale(&px(255, 0, 0));
        let p = g.get_pixel(0, 0);
        assert!(p[0] == p[1] && p[1] == p[2]);
    }

    #[test]
    fn auto_levels_stretches() {
        let mut img = RgbaImage::from_pixel(10, 10, Rgba([100, 100, 100, 255]));
        img.put_pixel(0, 0, Rgba([50, 50, 50, 255]));
        img.put_pixel(1, 0, Rgba([150, 150, 150, 255]));
        let out = auto_levels(&img);
        assert_eq!(out.get_pixel(0, 0)[0], 0);
        assert_eq!(out.get_pixel(1, 0)[0], 255);
    }

    #[test]
    fn pixelate_averages_blocks() {
        let mut img = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 255]));
        img.put_pixel(0, 0, Rgba([200, 200, 200, 255]));
        let out = pixelate(&img, 2);
        assert_eq!(out.get_pixel(1, 1)[0], 50);
    }
}
