//! Layer blend modes and compositing math.

use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Add,
    Subtract,
}

impl BlendMode {
    pub const ALL: [BlendMode; 14] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Add,
        BlendMode::Subtract,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::HardLight => "Hard Light",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Add => "Add (Linear Dodge)",
            BlendMode::Subtract => "Subtract",
        }
    }

    /// Blend one channel. `b` is the backdrop, `s` the source, both in 0..=1.
    pub fn channel(self, b: f32, s: f32) -> f32 {
        match self {
            BlendMode::Normal => s,
            BlendMode::Multiply => b * s,
            BlendMode::Screen => b + s - b * s,
            BlendMode::Overlay => BlendMode::HardLight.channel(s, b),
            BlendMode::Darken => b.min(s),
            BlendMode::Lighten => b.max(s),
            BlendMode::ColorDodge => {
                if b == 0.0 {
                    0.0
                } else if s >= 1.0 {
                    1.0
                } else {
                    (b / (1.0 - s)).min(1.0)
                }
            }
            BlendMode::ColorBurn => {
                if b >= 1.0 {
                    1.0
                } else if s <= 0.0 {
                    0.0
                } else {
                    1.0 - ((1.0 - b) / s).min(1.0)
                }
            }
            BlendMode::HardLight => {
                if s <= 0.5 {
                    b * 2.0 * s
                } else {
                    let s2 = 2.0 * s - 1.0;
                    b + s2 - b * s2
                }
            }
            BlendMode::SoftLight => {
                if s <= 0.5 {
                    b - (1.0 - 2.0 * s) * b * (1.0 - b)
                } else {
                    let d = if b <= 0.25 {
                        ((16.0 * b - 12.0) * b + 4.0) * b
                    } else {
                        b.sqrt()
                    };
                    b + (2.0 * s - 1.0) * (d - b)
                }
            }
            BlendMode::Difference => (b - s).abs(),
            BlendMode::Exclusion => b + s - 2.0 * b * s,
            BlendMode::Add => (b + s).min(1.0),
            BlendMode::Subtract => (b - s).max(0.0),
        }
    }
}

/// Composite `src` over `dst` in place (same size), using the W3C
/// separable blend formula with straight (non-premultiplied) alpha.
pub fn composite(dst: &mut RgbaImage, src: &RgbaImage, mode: BlendMode, opacity: f32) {
    debug_assert_eq!(dst.dimensions(), src.dimensions());
    for (d, s) in dst.pixels_mut().zip(src.pixels()) {
        *d = blend_pixel(*d, *s, mode, opacity);
    }
}

pub fn blend_pixel(d: Rgba<u8>, s: Rgba<u8>, mode: BlendMode, opacity: f32) -> Rgba<u8> {
    let sa = s[3] as f32 / 255.0 * opacity;
    if sa <= 0.0 {
        return d;
    }
    let ba = d[3] as f32 / 255.0;
    let ra = sa + ba * (1.0 - sa);
    let mut out = [0u8; 4];
    for c in 0..3 {
        let cs = s[c] as f32 / 255.0;
        let cb = d[c] as f32 / 255.0;
        let mixed = (1.0 - ba) * cs + ba * mode.channel(cb, cs);
        let co = (sa * mixed + ba * (1.0 - sa) * cb) / ra;
        out[c] = (co.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    out[3] = (ra.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    Rgba(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_opaque_replaces() {
        let p = blend_pixel(Rgba([10, 20, 30, 255]), Rgba([200, 100, 50, 255]), BlendMode::Normal, 1.0);
        assert_eq!(p, Rgba([200, 100, 50, 255]));
    }

    #[test]
    fn multiply_white_is_identity() {
        let p = blend_pixel(Rgba([10, 20, 30, 255]), Rgba([255, 255, 255, 255]), BlendMode::Multiply, 1.0);
        assert_eq!(p, Rgba([10, 20, 30, 255]));
    }

    #[test]
    fn transparent_source_keeps_backdrop() {
        let p = blend_pixel(Rgba([10, 20, 30, 255]), Rgba([200, 0, 0, 0]), BlendMode::Screen, 1.0);
        assert_eq!(p, Rgba([10, 20, 30, 255]));
    }

    #[test]
    fn half_opacity_mixes() {
        let p = blend_pixel(Rgba([0, 0, 0, 255]), Rgba([255, 255, 255, 255]), BlendMode::Normal, 0.5);
        assert!((p[0] as i32 - 128).abs() <= 1);
        assert_eq!(p[3], 255);
    }
}
