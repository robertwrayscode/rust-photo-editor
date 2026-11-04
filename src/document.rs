//! The image document: a stack of layers plus an optional selection mask.

use crate::blend::{self, BlendMode};
use image::{GrayImage, Luma, Rgba, RgbaImage, imageops};

#[derive(Clone)]
pub struct Layer {
    pub name: String,
    pub pixels: RgbaImage,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    /// When true, painting cannot change alpha (like Photoshop's "lock transparency").
    pub lock_alpha: bool,
}

impl Layer {
    pub fn new(name: impl Into<String>, w: u32, h: u32, fill: Rgba<u8>) -> Self {
        Self::from_image(name, RgbaImage::from_pixel(w, h, fill))
    }

    pub fn from_image(name: impl Into<String>, pixels: RgbaImage) -> Self {
        Self {
            name: name.into(),
            pixels,
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            lock_alpha: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// Build a rect from two corner points, clamped to `w x h`.
    pub fn from_corners(a: (f32, f32), b: (f32, f32), w: u32, h: u32) -> Option<Rect> {
        let x0 = a.0.min(b.0).max(0.0).floor() as u32;
        let y0 = a.1.min(b.1).max(0.0).floor() as u32;
        let x1 = (a.0.max(b.0).ceil().max(0.0) as u32).min(w);
        let y1 = (a.1.max(b.1).ceil().max(0.0) as u32).min(h);
        (x1 > x0 && y1 > y0).then(|| Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
    }
}

#[derive(Clone)]
pub struct Document {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<Layer>,
    pub active: usize,
    /// Selection mask: 255 = fully selected. `None` means everything is selected.
    pub selection: Option<GrayImage>,
}

impl Document {
    pub fn new(width: u32, height: u32, background: Rgba<u8>) -> Self {
        Self {
            width,
            height,
            layers: vec![Layer::new("Background", width, height, background)],
            active: 0,
            selection: None,
        }
    }

    pub fn from_image(img: RgbaImage) -> Self {
        let (width, height) = img.dimensions();
        Self {
            width,
            height,
            layers: vec![Layer::from_image("Background", img)],
            active: 0,
            selection: None,
        }
    }

    pub fn active_layer(&self) -> &Layer {
        &self.layers[self.active]
    }

    pub fn active_layer_mut(&mut self) -> &mut Layer {
        &mut self.layers[self.active]
    }

    /// Flatten all visible layers into one image.
    pub fn composite(&self) -> RgbaImage {
        let mut out = RgbaImage::new(self.width, self.height);
        for layer in self.layers.iter().filter(|l| l.visible) {
            blend::composite(&mut out, &layer.pixels, layer.blend, layer.opacity);
        }
        out
    }

    /// Recompute only the pixels of `out` inside `r` (used for fast brush updates).
    pub fn composite_region(&self, out: &mut RgbaImage, r: Rect) {
        let visible: Vec<&Layer> = self.layers.iter().filter(|l| l.visible).collect();
        for y in r.y..(r.y + r.h).min(self.height) {
            for x in r.x..(r.x + r.w).min(self.width) {
                let mut p = Rgba([0, 0, 0, 0]);
                for l in &visible {
                    p = blend::blend_pixel(p, *l.pixels.get_pixel(x, y), l.blend, l.opacity);
                }
                out.put_pixel(x, y, p);
            }
        }
    }

    /// How strongly pixel (x, y) is selected, 0..=1.
    pub fn selection_at(&self, x: u32, y: u32) -> f32 {
        match &self.selection {
            None => 1.0,
            Some(m) => m.get_pixel(x, y)[0] as f32 / 255.0,
        }
    }

    // ---- layer management ----

    pub fn add_layer(&mut self) {
        let n = self.layers.len() + 1;
        let layer = Layer::new(format!("Layer {n}"), self.width, self.height, Rgba([0, 0, 0, 0]));
        self.insert_above_active(layer);
    }

    pub fn insert_above_active(&mut self, layer: Layer) {
        let at = (self.active + 1).min(self.layers.len());
        self.layers.insert(at, layer);
        self.active = at;
    }

    /// Add an image as a new layer, centred on the canvas.
    pub fn add_image_layer(&mut self, name: String, img: &RgbaImage) {
        let mut canvas = RgbaImage::new(self.width, self.height);
        let x = (self.width as i64 - img.width() as i64) / 2;
        let y = (self.height as i64 - img.height() as i64) / 2;
        imageops::replace(&mut canvas, img, x, y);
        self.insert_above_active(Layer::from_image(name, canvas));
    }

    pub fn duplicate_layer(&mut self) {
        let mut l = self.active_layer().clone();
        l.name = format!("{} copy", l.name);
        self.insert_above_active(l);
    }

    pub fn delete_layer(&mut self) {
        if self.layers.len() > 1 {
            self.layers.remove(self.active);
            self.active = self.active.min(self.layers.len() - 1);
        }
    }

    pub fn move_layer_up(&mut self) {
        if self.active + 1 < self.layers.len() {
            self.layers.swap(self.active, self.active + 1);
            self.active += 1;
        }
    }

    pub fn move_layer_down(&mut self) {
        if self.active > 0 {
            self.layers.swap(self.active, self.active - 1);
            self.active -= 1;
        }
    }

    pub fn merge_down(&mut self) {
        if self.active == 0 {
            return;
        }
        let top = self.layers.remove(self.active);
        self.active -= 1;
        if top.visible {
            let below = &mut self.layers[self.active].pixels;
            blend::composite(below, &top.pixels, top.blend, top.opacity);
        }
    }

    pub fn flatten(&mut self) {
        let img = self.composite();
        self.layers = vec![Layer::from_image("Background", img)];
        self.active = 0;
    }

    // ---- whole-image transforms ----

    fn map_all(&mut self, f: impl Fn(&RgbaImage) -> RgbaImage) {
        for l in &mut self.layers {
            l.pixels = f(&l.pixels);
        }
        let (w, h) = self.layers[0].pixels.dimensions();
        self.width = w;
        self.height = h;
        self.selection = None;
    }

    pub fn crop(&mut self, r: Rect) {
        self.map_all(|p| imageops::crop_imm(p, r.x, r.y, r.w, r.h).to_image());
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.map_all(|p| imageops::resize(p, w.max(1), h.max(1), imageops::FilterType::Lanczos3));
    }

    pub fn rotate90(&mut self) {
        self.map_all(imageops::rotate90);
    }
    pub fn rotate270(&mut self) {
        self.map_all(imageops::rotate270);
    }
    pub fn rotate180(&mut self) {
        self.map_all(imageops::rotate180);
    }
    pub fn flip_h(&mut self) {
        self.map_all(imageops::flip_horizontal);
    }
    pub fn flip_v(&mut self) {
        self.map_all(imageops::flip_vertical);
    }

    // ---- selections ----

    pub fn select_all(&mut self) {
        self.selection = None;
    }

    pub fn select_rect(&mut self, r: Rect, ellipse: bool) {
        let mut m = GrayImage::new(self.width, self.height);
        let (cx, cy) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
        let (rx, ry) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let inside = if ellipse {
                    let dx = (x as f32 + 0.5 - cx) / rx;
                    let dy = (y as f32 + 0.5 - cy) / ry;
                    dx * dx + dy * dy <= 1.0
                } else {
                    true
                };
                if inside {
                    m.put_pixel(x, y, Luma([255]));
                }
            }
        }
        self.selection = Some(m);
    }

    pub fn invert_selection(&mut self) {
        let mut m = self
            .selection
            .take()
            .unwrap_or_else(|| GrayImage::from_pixel(self.width, self.height, Luma([255])));
        for p in m.pixels_mut() {
            p[0] = 255 - p[0];
        }
        self.selection = Some(m);
    }

    /// Bounding box of the selection, if any.
    pub fn selection_bounds(&self) -> Option<Rect> {
        let m = self.selection.as_ref()?;
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (x, y, p) in m.enumerate_pixels() {
            if p[0] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        (x0 <= x1).then(|| Rect { x: x0, y: y0, w: x1 - x0 + 1, h: y1 - y0 + 1 })
    }

    /// Clear selected pixels on the active layer to transparent.
    pub fn delete_selected(&mut self) {
        let sel = self.selection.clone();
        let layer = &mut self.layers[self.active];
        for (x, y, p) in layer.pixels.enumerate_pixels_mut() {
            let s = sel.as_ref().map_or(1.0, |m| m.get_pixel(x, y)[0] as f32 / 255.0);
            p[3] = (p[3] as f32 * (1.0 - s)).round() as u8;
        }
    }

    /// Apply a per-image filter to the active layer, respecting the selection.
    pub fn apply_to_active(&mut self, f: impl Fn(&RgbaImage) -> RgbaImage) {
        let filtered = f(&self.layers[self.active].pixels);
        let sel = self.selection.clone();
        let layer = &mut self.layers[self.active];
        match sel {
            None => layer.pixels = filtered,
            Some(m) => mix_by_mask(&mut layer.pixels, &filtered, &m),
        }
    }
}

/// `dst = lerp(dst, src, mask)` per pixel.
pub fn mix_by_mask(dst: &mut RgbaImage, src: &RgbaImage, mask: &GrayImage) {
    for ((d, s), m) in dst.pixels_mut().zip(src.pixels()).zip(mask.pixels()) {
        let t = m[0] as f32 / 255.0;
        for c in 0..4 {
            d[c] = (d[c] as f32 + (s[c] as f32 - d[c] as f32) * t).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_ops() {
        let mut d = Document::new(4, 4, Rgba([255, 255, 255, 255]));
        d.add_layer();
        assert_eq!(d.layers.len(), 2);
        assert_eq!(d.active, 1);
        d.active_layer_mut().pixels.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        d.merge_down();
        assert_eq!(d.layers.len(), 1);
        assert_eq!(*d.layers[0].pixels.get_pixel(0, 0), Rgba([255, 0, 0, 255]));
        assert_eq!(*d.layers[0].pixels.get_pixel(1, 0), Rgba([255, 255, 255, 255]));
    }

    #[test]
    fn crop_and_rotate() {
        let mut d = Document::new(10, 6, Rgba([0, 0, 0, 255]));
        d.crop(Rect { x: 1, y: 1, w: 4, h: 3 });
        assert_eq!((d.width, d.height), (4, 3));
        d.rotate90();
        assert_eq!((d.width, d.height), (3, 4));
    }

    #[test]
    fn selection_limits_filter() {
        let mut d = Document::new(4, 1, Rgba([0, 0, 0, 255]));
        d.select_rect(Rect { x: 0, y: 0, w: 2, h: 1 }, false);
        d.apply_to_active(|p| crate::adjust::invert(p));
        assert_eq!(d.layers[0].pixels.get_pixel(0, 0)[0], 255);
        assert_eq!(d.layers[0].pixels.get_pixel(3, 0)[0], 0);
        assert_eq!(d.selection_bounds(), Some(Rect { x: 0, y: 0, w: 2, h: 1 }));
    }
}
