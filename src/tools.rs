//! Painting and pixel tools: brushes, fill, gradient, shapes, magic wand.

use crate::document::{Document, Rect};
use image::{GrayImage, Luma, Rgba, RgbaImage};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    RectSelect,
    EllipseSelect,
    MagicWand,
    Crop,
    Brush,
    Pencil,
    Eraser,
    CloneStamp,
    Dodge,
    Burn,
    Smudge,
    Fill,
    Gradient,
    Rectangle,
    Ellipse,
    Eyedropper,
    Hand,
}

impl Tool {
    pub const ALL: [Tool; 18] = [
        Tool::Move,
        Tool::RectSelect,
        Tool::EllipseSelect,
        Tool::MagicWand,
        Tool::Crop,
        Tool::Brush,
        Tool::Pencil,
        Tool::Eraser,
        Tool::CloneStamp,
        Tool::Dodge,
        Tool::Burn,
        Tool::Smudge,
        Tool::Fill,
        Tool::Gradient,
        Tool::Rectangle,
        Tool::Ellipse,
        Tool::Eyedropper,
        Tool::Hand,
    ];

    /// (icon, name, keyboard shortcut)
    pub fn info(self) -> (&'static str, &'static str, Option<char>) {
        match self {
            Tool::Move => ("✥", "Move layer", Some('V')),
            Tool::RectSelect => ("⬚", "Rectangle select", Some('M')),
            Tool::EllipseSelect => ("◯", "Ellipse select", None),
            Tool::MagicWand => ("✨", "Magic wand", Some('W')),
            Tool::Crop => ("⛶", "Crop", Some('C')),
            Tool::Brush => ("🖌", "Brush", Some('B')),
            Tool::Pencil => ("✏", "Pencil", Some('N')),
            Tool::Eraser => ("⌫", "Eraser", Some('E')),
            Tool::CloneStamp => ("⎘", "Clone stamp (Alt+click sets source)", Some('S')),
            Tool::Dodge => ("☀", "Dodge (lighten)", Some('O')),
            Tool::Burn => ("☾", "Burn (darken)", None),
            Tool::Smudge => ("☝", "Smudge", Some('R')),
            Tool::Fill => ("🪣", "Paint bucket", Some('G')),
            Tool::Gradient => ("◐", "Gradient", None),
            Tool::Rectangle => ("▭", "Rectangle shape", Some('U')),
            Tool::Ellipse => ("⬭", "Ellipse shape", None),
            Tool::Eyedropper => ("💧", "Eyedropper", Some('I')),
            Tool::Hand => ("✋", "Hand (pan)", Some('H')),
        }
    }

    pub fn is_brush(self) -> bool {
        matches!(
            self,
            Tool::Brush | Tool::Pencil | Tool::Eraser | Tool::CloneStamp | Tool::Dodge | Tool::Burn | Tool::Smudge
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BrushSettings {
    pub size: f32,
    /// 0..=1, how much of the radius is fully opaque.
    pub hardness: f32,
    /// 0..=1, strength of each dab.
    pub flow: f32,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self { size: 20.0, hardness: 0.7, flow: 0.8 }
    }
}

/// State kept while a brush stroke is in progress.
pub struct Stroke {
    pub tool: Tool,
    pub settings: BrushSettings,
    pub color: Rgba<u8>,
    last: Option<(f32, f32)>,
    /// Distance left over from the last segment, so dabs stay evenly spaced.
    carry: f32,
    /// Layer pixels when the stroke began (clone stamp source).
    source: Option<RgbaImage>,
    pub clone_offset: (f32, f32),
    /// Colour picked up by the smudge tool.
    smudge: Option<[f32; 4]>,
}

impl Stroke {
    pub fn new(tool: Tool, settings: BrushSettings, color: Rgba<u8>, doc: &Document, clone_offset: (f32, f32)) -> Self {
        let source = (tool == Tool::CloneStamp).then(|| doc.active_layer().pixels.clone());
        Self { tool, settings, color, last: None, carry: 0.0, source, clone_offset, smudge: None }
    }

    /// Extend the stroke to `p`. Returns the area that changed.
    pub fn add_point(&mut self, doc: &mut Document, p: (f32, f32)) -> Option<Rect> {
        let spacing = (self.settings.size * if self.tool == Tool::Smudge { 0.1 } else { 0.2 }).max(1.0);
        let mut dabs = Vec::new();
        match self.last {
            None => dabs.push(p),
            Some(l) => {
                let (dx, dy) = (p.0 - l.0, p.1 - l.1);
                let len = (dx * dx + dy * dy).sqrt();
                let mut t = spacing - self.carry;
                while t <= len {
                    dabs.push((l.0 + dx * t / len, l.1 + dy * t / len));
                    t += spacing;
                }
                self.carry = len - (t - spacing);
            }
        }
        self.last = Some(p);
        let mut dirty: Option<Rect> = None;
        for d in dabs {
            if let Some(r) = self.dab(doc, d) {
                dirty = Some(union(dirty, r));
            }
        }
        dirty
    }

    fn dab(&mut self, doc: &mut Document, (cx, cy): (f32, f32)) -> Option<Rect> {
        let r = (self.settings.size / 2.0).max(0.5);
        let rect = Rect::from_corners((cx - r, cy - r), (cx + r, cy + r), doc.width, doc.height)?;
        let hard = self.settings.hardness.clamp(0.0, 1.0);
        let flow = self.settings.flow.clamp(0.0, 1.0);
        let pencil = self.tool == Tool::Pencil;

        // Smudge: blend the carried colour toward what's under the brush.
        if self.tool == Tool::Smudge {
            let under = average_under(&doc.active_layer().pixels, rect, cx, cy, r);
            let carried = self.smudge.get_or_insert(under);
            for c in 0..4 {
                carried[c] = carried[c] * 0.85 + under[c] * 0.15;
            }
        }
        let smudge = self.smudge;
        let sel = doc.selection.clone();
        let layer = &mut doc.layers[doc.active];
        let lock_alpha = layer.lock_alpha;

        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt() / r;
                if d > 1.0 {
                    continue;
                }
                let falloff = if pencil || d <= hard {
                    1.0
                } else {
                    let t = (d - hard) / (1.0 - hard).max(1e-4);
                    1.0 - t * t * (3.0 - 2.0 * t)
                };
                let s = sel.as_ref().map_or(1.0, |m| m.get_pixel(x, y)[0] as f32 / 255.0);
                let a = falloff * if pencil { 1.0 } else { flow } * s;
                if a <= 0.0 {
                    continue;
                }
                let px = layer.pixels.get_pixel_mut(x, y);
                match self.tool {
                    Tool::Brush | Tool::Pencil => paint_over(px, self.color, a, lock_alpha),
                    Tool::Eraser => {
                        if !lock_alpha {
                            px[3] = (px[3] as f32 * (1.0 - a)).round() as u8;
                        }
                    }
                    Tool::CloneStamp => {
                        let src = self.source.as_ref().unwrap();
                        let sx = x as i64 + self.clone_offset.0 as i64;
                        let sy = y as i64 + self.clone_offset.1 as i64;
                        if sx >= 0 && sy >= 0 && (sx as u32) < src.width() && (sy as u32) < src.height() {
                            let c = *src.get_pixel(sx as u32, sy as u32);
                            let a = a * c[3] as f32 / 255.0;
                            paint_over(px, Rgba([c[0], c[1], c[2], 255]), a, lock_alpha);
                        }
                    }
                    Tool::Dodge | Tool::Burn => {
                        let k = a * 0.15;
                        for c in 0..3 {
                            let v = px[c] as f32;
                            px[c] = if self.tool == Tool::Dodge { v + (255.0 - v) * k } else { v * (1.0 - k) }.round() as u8;
                        }
                    }
                    Tool::Smudge => {
                        let carried = smudge.unwrap();
                        let a = a * 0.5;
                        for c in 0..4 {
                            if c == 3 && lock_alpha {
                                continue;
                            }
                            px[c] = (px[c] as f32 + (carried[c] - px[c] as f32) * a).round() as u8;
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(rect)
    }
}

fn average_under(img: &RgbaImage, rect: Rect, cx: f32, cy: f32, r: f32) -> [f32; 4] {
    let mut acc = [0f32; 4];
    let mut n = 0.0;
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            if dx * dx + dy * dy <= r * r {
                let p = img.get_pixel(x, y);
                for c in 0..4 {
                    acc[c] += p[c] as f32;
                }
                n += 1.0;
            }
        }
    }
    if n > 0.0 { acc.map(|v| v / n) } else { acc }
}

/// Normal-blend `color` onto `px` with strength `a`.
pub fn paint_over(px: &mut Rgba<u8>, color: Rgba<u8>, a: f32, lock_alpha: bool) {
    let a = a * color[3] as f32 / 255.0;
    let da = px[3] as f32 / 255.0;
    let oa = if lock_alpha { da } else { a + da * (1.0 - a) };
    if oa <= 0.0 {
        return;
    }
    for c in 0..3 {
        let v = if lock_alpha {
            px[c] as f32 + (color[c] as f32 - px[c] as f32) * a
        } else {
            (color[c] as f32 * a + px[c] as f32 * da * (1.0 - a)) / oa
        };
        px[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    px[3] = (oa * 255.0).round() as u8;
}

pub fn union(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        None => b,
        Some(a) => {
            let x0 = a.x.min(b.x);
            let y0 = a.y.min(b.y);
            let x1 = (a.x + a.w).max(b.x + b.w);
            let y1 = (a.y + a.h).max(b.y + b.h);
            Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        }
    }
}

fn color_distance(a: Rgba<u8>, b: Rgba<u8>) -> u32 {
    (0..4).map(|c| (a[c] as i32 - b[c] as i32).unsigned_abs()).max().unwrap()
}

/// Pixels connected to (x, y) whose colour is within `tolerance` (0..=255).
/// With `contiguous == false`, every matching pixel in the image is selected.
pub fn similar_region(img: &RgbaImage, x: u32, y: u32, tolerance: u32, contiguous: bool) -> GrayImage {
    let (w, h) = img.dimensions();
    let target = *img.get_pixel(x, y);
    let mut mask = GrayImage::new(w, h);
    if !contiguous {
        for (px, py, p) in img.enumerate_pixels() {
            if color_distance(*p, target) <= tolerance {
                mask.put_pixel(px, py, Luma([255]));
            }
        }
        return mask;
    }
    let mut queue = VecDeque::from([(x, y)]);
    mask.put_pixel(x, y, Luma([255]));
    while let Some((cx, cy)) = queue.pop_front() {
        let neighbours = [
            (cx.wrapping_sub(1), cy),
            (cx + 1, cy),
            (cx, cy.wrapping_sub(1)),
            (cx, cy + 1),
        ];
        for (nx, ny) in neighbours {
            if nx < w && ny < h && mask.get_pixel(nx, ny)[0] == 0 && color_distance(*img.get_pixel(nx, ny), target) <= tolerance {
                mask.put_pixel(nx, ny, Luma([255]));
                queue.push_back((nx, ny));
            }
        }
    }
    mask
}

/// Paint-bucket fill on the active layer.
pub fn flood_fill(doc: &mut Document, x: u32, y: u32, color: Rgba<u8>, tolerance: u32, contiguous: bool) {
    let mut region = similar_region(&doc.active_layer().pixels, x, y, tolerance, contiguous);
    if let Some(sel) = &doc.selection {
        for (r, s) in region.pixels_mut().zip(sel.pixels()) {
            r[0] = ((r[0] as u32 * s[0] as u32) / 255) as u8;
        }
    }
    let layer = doc.active_layer_mut();
    let lock = layer.lock_alpha;
    for (px, m) in layer.pixels.pixels_mut().zip(region.pixels()) {
        if m[0] > 0 {
            paint_over(px, color, m[0] as f32 / 255.0, lock);
        }
    }
}

/// Linear gradient from `fg` at `a` to `bg` at `b`, over the selection.
pub fn linear_gradient(doc: &mut Document, a: (f32, f32), b: (f32, f32), fg: Rgba<u8>, bg: Rgba<u8>) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let sel = doc.selection.clone();
    let layer = doc.active_layer_mut();
    let lock = layer.lock_alpha;
    for (x, y, px) in layer.pixels.enumerate_pixels_mut() {
        let t = (((x as f32 + 0.5 - a.0) * dx + (y as f32 + 0.5 - a.1) * dy) / len2).clamp(0.0, 1.0);
        let c = Rgba(std::array::from_fn(|i| (fg[i] as f32 + (bg[i] as f32 - fg[i] as f32) * t).round() as u8));
        let s = sel.as_ref().map_or(1.0, |m| m.get_pixel(x, y)[0] as f32 / 255.0);
        paint_over(px, c, s, lock);
    }
}

/// Draw a filled (or outlined) rectangle / ellipse on the active layer.
pub fn draw_shape(doc: &mut Document, r: Rect, ellipse: bool, color: Rgba<u8>, outline: Option<f32>) {
    let (cx, cy) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
    let (rx, ry) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
    let sel = doc.selection.clone();
    let layer = doc.active_layer_mut();
    let lock = layer.lock_alpha;
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let inside = if ellipse {
                let d = ((fx - cx) / rx).powi(2) + ((fy - cy) / ry).powi(2);
                match outline {
                    None => d <= 1.0,
                    Some(t) => {
                        let inner = ((fx - cx) / (rx - t).max(0.1)).powi(2) + ((fy - cy) / (ry - t).max(0.1)).powi(2);
                        d <= 1.0 && (inner > 1.0 || rx <= t || ry <= t)
                    }
                }
            } else {
                match outline {
                    None => true,
                    Some(t) => {
                        let t = t as u32;
                        x < r.x + t || y < r.y + t || x + t >= r.x + r.w || y + t >= r.y + r.h
                    }
                }
            };
            if inside {
                let s = sel.as_ref().map_or(1.0, |m| m.get_pixel(x, y)[0] as f32 / 255.0);
                paint_over(layer.pixels.get_pixel_mut(x, y), color, s, lock);
            }
        }
    }
}

/// Shift a layer's pixels by (dx, dy); pixels moved off-canvas are lost.
pub fn offset_image(img: &RgbaImage, dx: i64, dy: i64) -> RgbaImage {
    let mut out = RgbaImage::new(img.width(), img.height());
    image::imageops::replace(&mut out, img, dx, dy);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_paints_centre() {
        let mut doc = Document::new(20, 20, Rgba([255, 255, 255, 255]));
        let mut s = Stroke::new(Tool::Pencil, BrushSettings { size: 5.0, hardness: 1.0, flow: 1.0 }, Rgba([0, 0, 0, 255]), &doc, (0.0, 0.0));
        s.add_point(&mut doc, (10.0, 10.0));
        assert_eq!(*doc.layers[0].pixels.get_pixel(10, 10), Rgba([0, 0, 0, 255]));
        assert_eq!(*doc.layers[0].pixels.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn stroke_interpolates() {
        let mut doc = Document::new(50, 10, Rgba([255, 255, 255, 255]));
        let mut s = Stroke::new(Tool::Pencil, BrushSettings { size: 4.0, hardness: 1.0, flow: 1.0 }, Rgba([0, 0, 0, 255]), &doc, (0.0, 0.0));
        s.add_point(&mut doc, (2.0, 5.0));
        s.add_point(&mut doc, (45.0, 5.0));
        assert_eq!(doc.layers[0].pixels.get_pixel(25, 5)[0], 0);
    }

    #[test]
    fn fill_stops_at_edges() {
        let mut doc = Document::new(5, 1, Rgba([255, 255, 255, 255]));
        doc.layers[0].pixels.put_pixel(2, 0, Rgba([0, 0, 0, 255]));
        flood_fill(&mut doc, 0, 0, Rgba([255, 0, 0, 255]), 10, true);
        assert_eq!(*doc.layers[0].pixels.get_pixel(1, 0), Rgba([255, 0, 0, 255]));
        assert_eq!(*doc.layers[0].pixels.get_pixel(3, 0), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn eraser_clears_alpha() {
        let mut doc = Document::new(10, 10, Rgba([255, 255, 255, 255]));
        let mut s = Stroke::new(Tool::Eraser, BrushSettings { size: 4.0, hardness: 1.0, flow: 1.0 }, Rgba([0, 0, 0, 255]), &doc, (0.0, 0.0));
        s.add_point(&mut doc, (5.0, 5.0));
        assert_eq!(doc.layers[0].pixels.get_pixel(5, 5)[3], 0);
    }
}
