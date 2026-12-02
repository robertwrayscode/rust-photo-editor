//! The phone-friendly fun features: one-tap looks, stickers, text, doodles,
//! collages, sky replacement, portrait blur, the camera, quick sharing and
//! two/three-finger taps for undo/redo.

use super::{Action, PhotoApp};
use crate::{
    document::{Document, Layer, mix_by_mask},
    fun::{self, Layout, Look, SkyStyle, Sticker, TextStyle},
    platform::{self, Target},
    tools::{BrushSettings, Tool},
};
use eframe::egui::{
    self, Align2, Color32, ColorImage, Context, Pos2, Sense, TextureHandle, TextureOptions, emath::Rot2, load::SizedTexture,
    pos2, vec2,
};
use image::{GrayImage, Rgba, RgbaImage};
use std::collections::HashMap;

/// The strip of thumbnails shown above the tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tray {
    #[default]
    None,
    Looks,
    Stickers,
}

/// A sticker or piece of text being positioned before it's stamped onto a new layer.
pub(super) struct Placing {
    img: RgbaImage,
    tex: TextureHandle,
    center: (f32, f32),
    scale: f32,
    angle: f32,
    layer_name: String,
}

/// A look being tried on. Tapping another look replaces it instead of stacking.
struct LookTry {
    look: Look,
    strength: f32,
    base: RgbaImage,
    full: RgbaImage,
    past_len: usize,
    label: String,
}

#[derive(Clone, Copy, PartialEq)]
enum EffectKind {
    Sky { style: SkyStyle, blend: f32, seed: u32 },
    Blur { amount: f32, show_subject: bool },
}

pub(super) struct EffectDialog {
    kind: EffectKind,
    original: RgbaImage,
    auto_mask: Option<GrayImage>,
    use_selection: bool,
    shown: Option<(EffectKind, bool)>,
}

#[derive(Clone, Copy, PartialEq)]
enum TextLook {
    Meme,
    Label,
    Plain,
}

pub(super) struct TextDraft {
    text: String,
    color: [u8; 4],
    look: TextLook,
    bold: bool,
}

pub(super) struct CollageDraft {
    photos: Vec<(RgbaImage, TextureHandle)>,
    layout: Layout,
    shape: usize,
    gap: f32,
    radius: f32,
    background: [u8; 4],
}

const SHAPES: [(&str, f32); 5] = [("Auto", 0.0), ("Square", 1.0), ("Portrait 4:5", 0.8), ("Story 9:16", 0.5625), ("Wide 3:2", 1.5)];

/// Finger-tap tracking for two-finger undo / three-finger redo.
#[derive(Default)]
struct Taps {
    down: HashMap<u64, Pos2>,
    starts: HashMap<u64, Pos2>,
    max: usize,
    moved: bool,
    start: f64,
}

pub(super) struct Fun {
    pub tray: Tray,
    /// Bumped whenever the whole canvas is re-rendered (so thumbnails know to update).
    pub version: u64,
    thumbs: Option<(u64, Vec<(Look, TextureHandle)>)>,
    look: Option<LookTry>,
    sticker_thumbs: Vec<(Sticker, TextureHandle)>,
    tint: [u8; 4],
    pub placing: Option<Placing>,
    text: Option<TextDraft>,
    pub effect: Option<EffectDialog>,
    collage: Option<CollageDraft>,
    taps: Taps,
}

impl Default for Fun {
    fn default() -> Self {
        Self {
            tray: Tray::None,
            version: 0,
            thumbs: None,
            look: None,
            sticker_thumbs: Vec::new(),
            tint: [255, 80, 120, 255],
            placing: None,
            text: None,
            effect: None,
            collage: None,
            taps: Taps::default(),
        }
    }
}

/// Bright colours for quick picking with a finger.
const SWATCHES: [[u8; 4]; 12] = [
    [255, 255, 255, 255],
    [0, 0, 0, 255],
    [235, 50, 60, 255],
    [255, 140, 30, 255],
    [255, 215, 40, 255],
    [60, 200, 90, 255],
    [40, 200, 220, 255],
    [40, 110, 240, 255],
    [140, 80, 220, 255],
    [255, 90, 170, 255],
    [140, 90, 50, 255],
    [128, 128, 128, 255],
];

/// A row of colour dots plus a full colour picker. Returns true if changed.
pub(super) fn swatches(ui: &mut egui::Ui, color: &mut [u8; 4]) -> bool {
    let mut changed = false;
    for c in SWATCHES {
        let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
        let col = Color32::from_rgb(c[0], c[1], c[2]);
        ui.painter().circle_filled(rect.center(), 11.0, col);
        let ring = if *color == c { Color32::from_rgb(140, 170, 255) } else { Color32::from_gray(90) };
        ui.painter().circle_stroke(rect.center(), 12.0, egui::Stroke::new(if *color == c { 3.0 } else { 1.0 }, ring));
        if resp.clicked() {
            *color = c;
            changed = true;
        }
    }
    changed |= ui.color_edit_button_srgba_unmultiplied(color).on_hover_text("Any colour").changed();
    changed
}

fn to_color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

pub(super) fn texture(ctx: &Context, name: &str, img: &RgbaImage) -> TextureHandle {
    ctx.load_texture(name, to_color_image(img), TextureOptions::LINEAR)
}

/// Shrink so the longer side is at most `max`.
pub(super) fn small(img: &RgbaImage, max: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img.clone();
    }
    let k = max as f32 / w.max(h) as f32;
    image::imageops::resize(img, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle)
}

impl PhotoApp {
    // ------------------------------------------------------------ actions

    /// Run one of the fun actions. Returns false if `a` isn't one of them.
    pub(super) fn run_fun(&mut self, ctx: &Context, a: &Action) -> bool {
        match a {
            Action::Camera => {
                platform::take_photo(&self.inbox, ctx);
                self.status = "Take a photo — it opens here ready to edit.".into();
            }
            Action::Share => {
                if platform::PHONE_FILES {
                    self.deliver("jpg");
                    if platform::is_touch() && !self.status.starts_with("Save failed") {
                        self.status = "📤 Tap “Save Image” to put it in Photos, or pick an app to share it.".into();
                    }
                } else {
                    self.modal = Some(super::Modal::Export);
                }
            }
            Action::Looks => self.toggle_tray(Tray::Looks),
            Action::Stickers => self.toggle_tray(Tray::Stickers),
            Action::AddText => {
                self.cancel_dialog();
                self.fun.text = Some(TextDraft { text: String::new(), color: [255, 255, 255, 255], look: TextLook::Meme, bold: true });
            }
            Action::Doodle => {
                self.cancel_dialog();
                self.edit("New doodle layer", |d| {
                    d.add_layer();
                    let i = d.active;
                    d.layers[i].name = "Doodle".into();
                });
                self.tool = Tool::Brush;
                let short = self.doc.width.min(self.doc.height) as f32;
                self.brush = BrushSettings { size: (short / 90.0).max(4.0).round(), hardness: 0.85, flow: 1.0 };
                if self.fg == [0, 0, 0, 255] || self.fg == [255, 255, 255, 255] {
                    self.fg = [235, 50, 60, 255];
                }
                self.status = "Draw with your finger on its own layer. Tap with two fingers to undo.".into();
            }
            Action::Collage => {
                self.cancel_dialog();
                if self.fun.collage.is_none() {
                    self.fun.collage = Some(CollageDraft {
                        photos: Vec::new(),
                        layout: Layout::Grid4,
                        shape: 0,
                        gap: 24.0,
                        radius: 16.0,
                        background: [255, 255, 255, 255],
                    });
                }
            }
            Action::Sky => self.open_effect(EffectKind::Sky { style: SkyStyle::Sunset, blend: 0.5, seed: 1 }),
            Action::PortraitBlur => self.open_effect(EffectKind::Blur { amount: 45.0, show_subject: false }),
            _ => return false,
        }
        true
    }

    fn toggle_tray(&mut self, t: Tray) {
        self.fun.tray = if self.fun.tray == t { Tray::None } else { t };
        if t == Tray::Looks && self.fun.tray == t {
            self.status = "Tap a look to try it on. Tap another to swap; Undo goes back.".into();
        }
        if t == Tray::Stickers && self.fun.tray == t {
            self.status = "Tap a sticker, then drag it into place. Pinch to resize and twist to rotate.".into();
        }
    }

    // ------------------------------------------------------------ bars

    /// Phone layout: a row of big buttons for the fun features.
    pub(super) fn fun_bar(&mut self, ui: &mut egui::Ui) {
        let mut run = None;
        egui::ScrollArea::horizontal().id_salt("fun_scroll").show(ui, |ui| {
            ui.horizontal(|ui| {
                if platform::HAS_CAMERA && ui.button("📷 Camera").clicked() {
                    run = Some(Action::Camera);
                }
                // New features up front so they're easy to find.
                if self.magic_button(ui) {
                    run = Some(Action::Magic);
                }
                if self.wild_button(ui) {
                    run = Some(Action::Wild);
                }
                if ui.selectable_label(self.fun.tray == Tray::Looks, "🎨 Filters").clicked() {
                    run = Some(Action::Looks);
                }
                if ui.selectable_label(self.fun.tray == Tray::Stickers, "😀 Stickers").clicked() {
                    run = Some(Action::Stickers);
                }
                if ui.button("🔤 Text").clicked() {
                    run = Some(Action::AddText);
                }
                if ui.button("✍ Draw").clicked() {
                    run = Some(Action::Doodle);
                }
                if ui.button("🖼 Collage").clicked() {
                    run = Some(Action::Collage);
                }
                if ui.button("🌅 Sky").clicked() {
                    run = Some(Action::Sky);
                }
                if ui.button("👤 Blur background").clicked() {
                    run = Some(Action::PortraitBlur);
                }
            });
        });
        if let Some(a) = run {
            self.run(ui.ctx(), a);
        }
    }

    /// The "Fun" menu on the desktop menu bar.
    pub(super) fn fun_menu_items() -> Vec<Action> {
        let mut v = Vec::new();
        if platform::HAS_CAMERA {
            v.push(Action::Camera);
        }
        v.extend([Action::Looks, Action::Stickers, Action::AddText, Action::Doodle, Action::Collage, Action::Sky, Action::PortraitBlur, Action::Share]);
        v
    }

    /// The thumbnail strip (looks or stickers).
    pub(super) fn tray_ui(&mut self, ui: &mut egui::Ui) {
        match self.fun.tray {
            Tray::Looks => self.looks_tray(ui),
            Tray::Stickers => self.stickers_tray(ui),
            Tray::None => {}
        }
    }

    // ------------------------------------------------------------ looks

    fn look_valid(&self) -> bool {
        self.fun.look.as_ref().is_some_and(|l| {
            self.history.past.len() == l.past_len
                && self.history.future.is_empty()
                && self.history.current_label == l.label
                && self.doc.active_layer().pixels.dimensions() == l.base.dimensions()
        })
    }

    fn looks_tray(&mut self, ui: &mut egui::Ui) {
        let trying = self.look_valid();
        if !trying {
            self.fun.look = None;
        }
        // (Re)make thumbnails from the current picture, but not while a look is on
        // (the thumbnails should show each look applied to the original).
        let stale = self.fun.thumbs.as_ref().is_none_or(|(v, _)| *v != self.fun.version);
        if stale && !trying {
            let src = fun::cover(&small(&self.canvas, 240), 84, 84);
            let ctx = ui.ctx().clone();
            let thumbs = Look::ALL.iter().map(|&l| (l, texture(&ctx, &format!("look-{}", l.name()), &l.apply(&src)))).collect();
            self.fun.thumbs = Some((self.fun.version, thumbs));
        }
        let current = self.fun.look.as_ref().map(|l| l.look);
        let mut pick = None;
        egui::ScrollArea::horizontal().id_salt("looks_scroll").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some((_, thumbs)) = &self.fun.thumbs {
                    for (look, tex) in thumbs {
                        ui.vertical(|ui| {
                            let selected = current == Some(*look) || (current.is_none() && *look == Look::Original);
                            let img = egui::Image::new(SizedTexture::new(tex.id(), vec2(64.0, 64.0))).corner_radius(8.0);
                            if ui.add(egui::Button::image(img).selected(selected)).clicked() {
                                pick = Some(*look);
                            }
                            ui.small(look.name());
                        });
                    }
                }
            });
        });
        if let Some(l) = self.fun.look.as_mut() {
            let mut s = l.strength * 100.0;
            ui.horizontal(|ui| {
                ui.label(format!("{} strength", l.look.name()));
                if ui.add(egui::Slider::new(&mut s, 0.0..=100.0).suffix("%")).changed() {
                    l.strength = s / 100.0;
                    pick = pick.or(Some(l.look));
                }
            });
        }
        if let Some(l) = pick {
            self.try_look(l);
        }
    }

    fn try_look(&mut self, look: Look) {
        self.cancel_dialog();
        let label = format!("Look: {}", look.name());
        if self.look_valid() {
            let l = self.fun.look.as_mut().unwrap();
            if l.look != look {
                l.full = look.apply(&l.base);
                l.look = look;
            }
            l.label = label.clone();
        } else {
            if look == Look::Original {
                return;
            }
            let base = self.doc.active_layer().pixels.clone();
            self.checkpoint(&label);
            let full = look.apply(&base);
            self.fun.look = Some(LookTry { look, strength: 1.0, base, full, past_len: self.history.past.len(), label: label.clone() });
        }
        let l = self.fun.look.as_ref().unwrap();
        let mut out = if l.strength >= 0.999 { l.full.clone() } else { blend(&l.base, &l.full, l.strength) };
        if let Some(m) = &self.doc.selection {
            let mut b = l.base.clone();
            mix_by_mask(&mut b, &out, m);
            out = b;
        }
        self.doc.active_layer_mut().pixels = out;
        self.history.current_label = label.clone();
        self.status = label;
        self.full_refresh = true;
    }

    // ------------------------------------------------------------ stickers

    fn stickers_tray(&mut self, ui: &mut egui::Ui) {
        if self.fun.sticker_thumbs.is_empty() {
            let ctx = ui.ctx().clone();
            self.fun.sticker_thumbs = Sticker::DRAWN
                .iter()
                .map(|&s| (s, texture(&ctx, &format!("sticker-{}", s.name()), &s.render_sized(Rgba([0, 0, 0, 255]), 96, false))))
                .collect();
        }
        let mut pick = None;
        egui::ScrollArea::horizontal().id_salt("stickers_scroll").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (s, tex) in &self.fun.sticker_thumbs {
                    let img = egui::Image::new(SizedTexture::new(tex.id(), vec2(52.0, 52.0)));
                    if ui.add(egui::Button::image(img)).on_hover_text(s.name()).clicked() {
                        pick = Some(*s);
                    }
                }
                ui.separator();
                for &c in fun::EMOJI_STICKERS {
                    let t = egui::RichText::new(c.to_string()).size(30.0).color(Color32::from_rgb(self.fun.tint[0], self.fun.tint[1], self.fun.tint[2]));
                    if ui.add(egui::Button::new(t).min_size(vec2(52.0, 58.0))).clicked() {
                        pick = Some(Sticker::Emoji(c));
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Emoji colour");
            egui::ScrollArea::horizontal().id_salt("tint_scroll").show(ui, |ui| ui.horizontal(|ui| swatches(ui, &mut self.fun.tint)));
        });
        if let Some(s) = pick {
            let img = s.render(Rgba(self.fun.tint));
            let short = self.doc.width.min(self.doc.height) as f32;
            let scale = short * 0.4 / img.width().max(1) as f32;
            self.start_placing(ui.ctx(), img, scale, format!("Sticker: {}", s.name()));
        }
    }

    fn start_placing(&mut self, ctx: &Context, img: RgbaImage, scale: f32, layer_name: String) {
        self.cancel_dialog();
        let tex = texture(ctx, "placing", &img);
        let center = (self.doc.width as f32 / 2.0, self.doc.height as f32 / 2.0);
        self.fun.placing = Some(Placing { img, tex, center, scale, angle: 0.0, layer_name });
        self.status = "Drag to move. Pinch to resize, twist to rotate. Tap ✔ when done.".into();
    }

    fn finish_placing(&mut self) {
        let Some(p) = self.fun.placing.take() else { return };
        let layer = fun::place(self.doc.width, self.doc.height, &p.img, p.center, p.scale, p.angle);
        let name = p.layer_name.clone();
        self.edit(&format!("Add {}", name.to_lowercase()), |d| d.insert_above_active(Layer::from_image(name, layer)));
    }

    /// Two-finger gesture while placing: resize, rotate and move the sticker.
    pub(super) fn placing_gesture(&mut self, mt: &egui::MultiTouchInfo) {
        let zoom = self.zoom;
        if let Some(p) = &mut self.fun.placing {
            p.scale = (p.scale * mt.zoom_delta).clamp(0.01, 50.0);
            p.angle += mt.rotation_delta;
            p.center.0 += mt.translation_delta.x / zoom;
            p.center.1 += mt.translation_delta.y / zoom;
        }
    }

    /// Draw the sticker being placed and handle one-finger dragging / mouse wheel.
    /// Returns true if it used the pointer (so tools don't paint).
    pub(super) fn placing_canvas(&mut self, ui: &mut egui::Ui, resp: &egui::Response, origin: Pos2, rect: egui::Rect) -> bool {
        let zoom = self.zoom;
        let Some(p) = &mut self.fun.placing else { return false };
        if resp.dragged() && !self.gesture {
            let d = resp.drag_delta() / zoom;
            p.center.0 += d.x;
            p.center.1 += d.y;
        }
        // Desktop: wheel resizes, Shift+wheel rotates.
        let (scroll, shift) = ui.ctx().input(|i| (i.smooth_scroll_delta.y, i.modifiers.shift));
        if scroll != 0.0 && resp.hovered() {
            if shift {
                p.angle += scroll / 300.0;
            } else {
                p.scale = (p.scale * (scroll / 300.0).exp()).clamp(0.01, 50.0);
            }
        }
        let size = vec2(p.img.width() as f32, p.img.height() as f32) * p.scale * zoom;
        let c = origin + vec2(p.center.0, p.center.1) * zoom;
        let r = egui::Rect::from_center_size(c, size);
        let mut mesh = egui::Mesh::with_texture(p.tex.id());
        mesh.add_rect_with_uv(r, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        mesh.rotate(Rot2::from_angle(p.angle), c);
        let painter = ui.painter_at(rect);
        painter.add(mesh);
        // Dashed-looking frame around it.
        let rot = Rot2::from_angle(p.angle);
        let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|q| c + rot * (q - c));
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            painter.line_segment([a, b], egui::Stroke::new(3.0, Color32::from_black_alpha(120)));
            painter.line_segment([a, b], egui::Stroke::new(1.5, Color32::from_rgb(140, 170, 255)));
        }
        // Done / cancel buttons floating over the canvas.
        let mut done = false;
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("placing_buttons"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -(ui.ctx().content_rect().bottom() - rect.bottom()) - 12.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(egui::RichText::new("✔ Done").size(18.0)).clicked() {
                            done = true;
                        }
                        if ui.button(egui::RichText::new("✖ Cancel").size(18.0)).clicked() {
                            cancel = true;
                        }
                        if ui.button("⟲").on_hover_text("Rotate left").clicked() {
                            p.angle -= std::f32::consts::FRAC_PI_8;
                        }
                        if ui.button("⟳").on_hover_text("Rotate right").clicked() {
                            p.angle += std::f32::consts::FRAC_PI_8;
                        }
                        if ui.button("➖").on_hover_text("Smaller").clicked() {
                            p.scale /= 1.2;
                        }
                        if ui.button("➕").on_hover_text("Bigger").clicked() {
                            p.scale *= 1.2;
                        }
                    });
                });
            });
        if done {
            self.finish_placing();
        } else if cancel {
            self.fun.placing = None;
            self.status = "Cancelled".into();
        }
        true
    }

    // ------------------------------------------------------------ text

    fn text_window(&mut self, ctx: &Context) {
        let Some(t) = &mut self.fun.text else { return };
        let mut open = true;
        let mut add = false;
        let mut cancel = false;
        window(ctx, "🔤 Add text", &mut open, true).show(ctx, |ui| {
            let edit = ui.add(egui::TextEdit::multiline(&mut t.text).hint_text("Type your text…").desired_rows(2).desired_width(f32::INFINITY));
            if t.text.is_empty() && !edit.has_focus() && !edit.lost_focus() {
                edit.request_focus();
            }
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut t.look, TextLook::Meme, "Outlined");
                ui.selectable_value(&mut t.look, TextLook::Label, "Label");
                ui.selectable_value(&mut t.look, TextLook::Plain, "Shadow");
                ui.checkbox(&mut t.bold, "Bold");
            });
            ui.horizontal_wrapped(|ui| {
                swatches(ui, &mut t.color);
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!t.text.trim().is_empty(), egui::Button::new("✔ Add")).clicked() {
                    add = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if add {
            let t = self.fun.text.take().unwrap();
            let color = Rgba(t.color);
            let contrast = if luminance(t.color) > 0.55 { Rgba([0, 0, 0, 255]) } else { Rgba([255, 255, 255, 255]) };
            let style = match t.look {
                TextLook::Meme => TextStyle { color, outline: Some(contrast), background: None, bold: t.bold, shadow: false },
                TextLook::Label => TextStyle { color: contrast, outline: None, background: Some(color), bold: t.bold, shadow: true },
                TextLook::Plain => TextStyle { color, outline: None, background: None, bold: t.bold, shadow: true },
            };
            match fun::render_text(t.text.trim(), 160.0, &style) {
                Some(img) => {
                    let (w, h) = (self.doc.width as f32, self.doc.height as f32);
                    let scale = (w * 0.8 / img.width() as f32).min(h * 0.3 / img.height() as f32);
                    let first_line: String = t.text.trim().lines().next().unwrap_or("").chars().take(20).collect();
                    self.start_placing(ctx, img, scale, format!("Text: {first_line}"));
                }
                None => self.status = "Nothing to add.".into(),
            }
        } else if cancel || !open {
            self.fun.text = None;
        }
    }

    // ------------------------------------------------------------ sky & portrait blur

    fn open_effect(&mut self, kind: EffectKind) {
        self.cancel_dialog();
        let original = self.doc.active_layer().pixels.clone();
        let auto_mask = match kind {
            EffectKind::Sky { .. } => fun::detect_sky(&original),
            EffectKind::Blur { .. } => Some(fun::detect_subject(&original)),
        };
        let use_selection = self.doc.selection.is_some();
        if matches!(kind, EffectKind::Sky { .. }) && auto_mask.is_none() && !use_selection {
            self.status = "Couldn't spot a sky. Select it with the magic wand ✨ and try again.".into();
        }
        self.fun.effect = Some(EffectDialog { kind, original, auto_mask, use_selection, shown: None });
    }

    pub(super) fn cancel_effect(&mut self) {
        if let Some(e) = self.fun.effect.take()
            && e.shown.is_some()
        {
            self.doc.active_layer_mut().pixels = e.original;
            self.full_refresh = true;
        }
    }

    fn effect_window(&mut self, ctx: &Context) {
        let has_sel = self.doc.selection.is_some();
        let Some(e) = &mut self.fun.effect else { return };
        let mut open = true;
        let mut ok = false;
        let mut cancel = false;
        let title = if matches!(e.kind, EffectKind::Sky { .. }) { "🌅 Replace sky" } else { "👤 Blur background" };
        window(ctx, title, &mut open, false).show(ctx, |ui| {
            match &mut e.kind {
                EffectKind::Sky { style, blend, seed } => {
                    ui.horizontal_wrapped(|ui| {
                        for s in SkyStyle::ALL {
                            ui.selectable_value(style, s, s.name());
                        }
                    });
                    ui.add(egui::Slider::new(blend, 0.0..=1.0).text("Match the light"));
                    if ui.button("☁ New clouds").clicked() {
                        *seed += 1;
                    }
                    if e.auto_mask.is_none() && !e.use_selection {
                        ui.colored_label(Color32::YELLOW, "No sky found. Select the sky first (magic wand ✨), then try again.");
                    }
                }
                EffectKind::Blur { amount, show_subject } => {
                    ui.add(egui::Slider::new(amount, 0.0..=100.0).text("Blur"));
                    ui.checkbox(show_subject, "Show what stays sharp");
                    ui.weak("Works best with the person or thing in the middle.");
                }
            }
            if has_sel {
                let what = if matches!(e.kind, EffectKind::Sky { .. }) { "Use my selection as the sky" } else { "Keep my selection sharp" };
                ui.checkbox(&mut e.use_selection, what);
            } else {
                ui.weak("Tip: select an area first to choose it yourself.");
            }
            ui.horizontal(|ui| {
                if ui.button("✔ Apply").clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        // Re-render when settings change (and not mid-drag on a slider: big photos are slow).
        let want = (e.kind, e.use_selection);
        let busy = ctx.input(|i| i.pointer.any_down());
        if (e.shown != Some(want) && !busy) || (ok && e.shown != Some(want)) {
            let mask = if e.use_selection { self.doc.selection.clone() } else { e.auto_mask.clone() };
            let out = match (e.kind, &mask) {
                (EffectKind::Sky { style, blend, seed }, Some(m)) => fun::replace_sky(&e.original, m, style, blend, seed),
                (EffectKind::Blur { amount, show_subject }, Some(m)) => {
                    let mut out = fun::portrait_blur(&e.original, m, amount);
                    if show_subject && !ok {
                        for (p, s) in out.pixels_mut().zip(m.pixels()) {
                            let t = s[0] as f32 / 255.0 * 0.45;
                            p[0] = (p[0] as f32 + (255.0 - p[0] as f32) * t) as u8;
                            p[1] = (p[1] as f32 * (1.0 - t)) as u8;
                            p[2] = (p[2] as f32 * (1.0 - t)) as u8;
                        }
                    }
                    out
                }
                _ => e.original.clone(),
            };
            self.doc.active_layer_mut().pixels = out;
            e.shown = Some(want);
            self.full_refresh = true;
        }
        if ok {
            let e = self.fun.effect.take().unwrap();
            if let EffectKind::Blur { show_subject: true, amount } = e.kind {
                // The preview had the "sharp area" tint on; apply the clean version.
                let mask = if e.use_selection { self.doc.selection.clone() } else { e.auto_mask.clone() };
                if let Some(m) = mask {
                    self.doc.active_layer_mut().pixels = fun::portrait_blur(&e.original, &m, amount);
                }
            }
            let label = if matches!(e.kind, EffectKind::Sky { .. }) { "Replace sky" } else { "Blur background" };
            let mut before = self.doc.clone();
            before.active_layer_mut().pixels = e.original;
            self.history.push(label, &before);
            self.modified = true;
            self.full_refresh = true;
            self.status = label.into();
        } else if cancel || !open {
            self.cancel_effect();
        }
    }

    // ------------------------------------------------------------ collage

    /// A photo picked for the collage arrived.
    pub(super) fn receive_collage(&mut self, ctx: &Context, name: &str, bytes: &[u8]) {
        if self.fun.collage.is_none() {
            self.run_fun(ctx, &Action::Collage);
        }
        match crate::io::decode(bytes) {
            Ok(img) => {
                let img = small(&img, 2048);
                let tex = texture(ctx, &format!("collage-{name}"), &fun::cover(&small(&img, 160), 64, 64));
                if let Some(c) = &mut self.fun.collage {
                    c.photos.push((img, tex));
                }
            }
            Err(e) => self.status = format!("Could not open {name}: {e}"),
        }
    }

    fn collage_window(&mut self, ctx: &Context) {
        let Some(c) = &mut self.fun.collage else { return };
        let mut open = true;
        let mut make = false;
        let mut cancel = false;
        let mut add = false;
        let mut add_current = false;
        window(ctx, "🖼 Collage", &mut open, false).show(ctx, |ui| {
            ui.label(format!("{} photo(s) — the layout needs {}. Photos repeat if there are fewer.", c.photos.len(), c.layout.cells().len()));
            egui::ScrollArea::horizontal().id_salt("collage_photos").show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut remove = None;
                    for (i, (_, tex)) in c.photos.iter().enumerate() {
                        let img = egui::Image::new(SizedTexture::new(tex.id(), vec2(52.0, 52.0))).corner_radius(6.0);
                        if ui.add(egui::Button::image(img)).on_hover_text("Tap to remove").clicked() {
                            remove = Some(i);
                        }
                    }
                    if let Some(i) = remove {
                        let _ = c.photos.remove(i);
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("➕ Add photos").clicked() {
                    add = true;
                }
                if ui.button("➕ Current picture").clicked() {
                    add_current = true;
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for l in Layout::ALL {
                    ui.selectable_value(&mut c.layout, l, l.name());
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (i, (name, _)) in SHAPES.iter().enumerate() {
                    ui.selectable_value(&mut c.shape, i, *name);
                }
            });
            ui.add(egui::Slider::new(&mut c.gap, 0.0..=80.0).text("Spacing"));
            ui.add(egui::Slider::new(&mut c.radius, 0.0..=120.0).text("Round corners"));
            ui.horizontal_wrapped(|ui| {
                ui.label("Background");
                swatches(ui, &mut c.background);
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!c.photos.is_empty(), egui::Button::new("✔ Make collage")).clicked() {
                    make = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if add {
            platform::pick_image(&self.inbox, Target::Collage, ctx);
        }
        if add_current {
            let img = small(&self.canvas, 2048);
            let tex = texture(ctx, "collage-current", &fun::cover(&small(&img, 160), 64, 64));
            if let Some(c) = &mut self.fun.collage {
                c.photos.push((img, tex));
            }
        }
        if make {
            let c = self.fun.collage.take().unwrap();
            let aspect = if c.shape == 0 { c.layout.default_aspect() } else { SHAPES[c.shape].1 };
            let (w, h) = if aspect >= 1.0 { (2048, (2048.0 / aspect) as u32) } else { ((2048.0 * aspect) as u32, 2048) };
            let photos: Vec<RgbaImage> = c.photos.into_iter().map(|(p, _)| p).collect();
            let img = fun::collage(&photos, c.layout, w, h, c.gap, c.radius, Rgba(c.background));
            self.cancel_dialog();
            self.edit("Collage", |d| *d = Document::from_image(img));
            self.fit_pending = true;
            self.name = "Collage".into();
            self.status = "Collage made! Add stickers or text, then tap 📤 Share.".into();
        } else if cancel || !open {
            self.fun.collage = None;
        }
    }

    // ------------------------------------------------------------ share & windows

    /// All the fun feature windows, drawn every frame.
    pub(super) fn fun_windows(&mut self, ctx: &Context) {
        self.text_window(ctx);
        self.effect_window(ctx);
        self.collage_window(ctx);
        if let Some(name) = platform::share_waiting() {
            let mut open = true;
            window(ctx, "📤 Ready to save", &mut open, false).show(ctx, |ui| {
                ui.label(format!("{name} is ready. Tap below, then “Save Image” to put it in Photos, or pick an app to share it."));
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new("💾 Save / Share").size(18.0)).clicked() {
                        platform::share_again();
                    }
                    if ui.button("Cancel").clicked() {
                        platform::forget_share();
                    }
                });
            });
            if !open {
                platform::forget_share();
            }
        }
    }

    /// Tap with two fingers to undo, three to redo (like other iPhone drawing apps).
    pub(super) fn finger_taps(&mut self, ctx: &Context) -> Option<Action> {
        let now = ctx.input(|i| i.time);
        let events = ctx.input(|i| i.events.clone());
        let t = &mut self.fun.taps;
        let mut result = None;
        for e in events {
            if let egui::Event::Touch { id, phase, pos, .. } = e {
                match phase {
                    egui::TouchPhase::Start => {
                        if t.down.is_empty() {
                            *t = Taps { start: now, ..Default::default() };
                        }
                        t.down.insert(id.0, pos);
                        t.starts.insert(id.0, pos);
                        t.max = t.max.max(t.down.len());
                    }
                    egui::TouchPhase::Move => {
                        if t.starts.get(&id.0).is_some_and(|s| s.distance(pos) > 24.0) {
                            t.moved = true;
                        }
                        t.down.insert(id.0, pos);
                    }
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                        t.down.remove(&id.0);
                        if t.down.is_empty() {
                            if !t.moved && t.max >= 2 && now - t.start < 0.4 {
                                result = Some(if t.max == 2 { Action::Undo } else { Action::Redo });
                            }
                            t.max = 0;
                        }
                    }
                }
            }
        }
        if self.fun.placing.is_some() { None } else { result }
    }

    /// Keep everything consistent when a new picture is opened.
    pub(super) fn fun_reset(&mut self) {
        self.fun.look = None;
        self.fun.placing = None;
        self.fun.effect = None;
    }
}

fn luminance(c: [u8; 4]) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

fn blend(a: &RgbaImage, b: &RgbaImage, t: f32) -> RgbaImage {
    let mut out = a.clone();
    for (p, q) in out.pixels_mut().zip(b.pixels()) {
        for c in 0..3 {
            p[c] = (p[c] as f32 + (q[c] as f32 - p[c] as f32) * t).round() as u8;
        }
    }
    out
}

/// A dialog window that fits on a phone screen: near the top (above the
/// keyboard) for typing, otherwise at the bottom so the photo stays visible.
pub(super) fn window<'a>(ctx: &Context, title: &'a str, open: &'a mut bool, top: bool) -> egui::Window<'a> {
    let screen = ctx.content_rect();
    let width = (screen.width() - 24.0).min(380.0);
    let (pivot, y) = if top { (Align2::CENTER_TOP, screen.top() + 90.0) } else { (Align2::CENTER_BOTTOM, screen.bottom() - 8.0) };
    egui::Window::new(title)
        .id(egui::Id::unique(title))
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(width)
        .max_width(width)
        .pivot(pivot)
        .default_pos(pos2(screen.center().x, y))
}
