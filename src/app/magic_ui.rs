//! The "✨ Magic" features: edit timeline, time machine, colour match, smart crop,
//! recipe codes, secret messages and living photos. The picture maths is in
//! `crate::magic`; this file is the buttons and windows.

use super::fun_ui::{small, texture, window};
use super::{Action, PhotoApp};
use crate::{
    document::{Layer, Rect},
    fun,
    magic::{self, CROP_SHAPES, Era, Lut, Motion, Recipe},
    platform::{self, Target},
};
use eframe::egui::{self, Color32, Context, TextureHandle, load::SizedTexture, vec2};
use image::RgbaImage;

/// What the Magic strip at the bottom shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    None,
    Menu,
    Timeline,
    Eras,
    Crops,
}

struct MatchDialog {
    original: RgbaImage,
    reference: Option<TextureHandle>,
    lut: Option<Lut>,
    strength: f32,
    shown: Option<f32>,
}

#[derive(PartialEq)]
enum SecretMode {
    Hide,
    Read,
}

struct SecretDialog {
    mode: SecretMode,
    text: String,
    password: String,
    result: Option<Result<String, String>>,
    done: bool,
}

struct RecipeDialog {
    mine: Result<String, String>,
    input: String,
    strength: f32,
}

struct LivingDialog {
    motion: Motion,
    speed: f32,
    frames: Vec<TextureHandle>,
    shown: Option<(Motion, f32, u64)>,
    uses_selection: bool,
}

#[derive(Default)]
pub(super) struct Magic {
    pub panel: Panel,
    /// Time of the last step while the timeline is playing.
    playing: Option<f64>,
    era_thumbs: Option<(u64, Vec<(Era, TextureHandle)>)>,
    era_seed: u32,
    /// The era last applied and the undo depth right after it (so tapping another swaps it).
    era_applied: Option<(Era, usize)>,
    crops: Option<(u64, Vec<(&'static str, Rect, TextureHandle)>)>,
    matcher: Option<MatchDialog>,
    secret: Option<SecretDialog>,
    /// This photo holds a hidden message, so share it as PNG (JPEG would wipe it).
    pub secret_inside: bool,
    recipe: Option<RecipeDialog>,
    living: Option<LivingDialog>,
}

impl PhotoApp {
    pub(super) fn magic_menu_items() -> Vec<Action> {
        vec![
            Action::Timeline,
            Action::TimeMachine,
            Action::ColorMatch,
            Action::SmartCrop,
            Action::Recipe,
            Action::SecretMessage,
            Action::LivingPhoto,
        ]
    }

    /// Run one of the magic actions. Returns false if `a` isn't one of them.
    pub(super) fn run_magic(&mut self, ctx: &Context, a: &Action) -> bool {
        match a {
            Action::Magic => {
                self.magic.panel = if self.magic.panel == Panel::None { Panel::Menu } else { Panel::None };
                self.magic.playing = None;
            }
            Action::Timeline => {
                self.magic.panel = Panel::Timeline;
                self.status = "Drag the slider to go back to any version. Edit from there to branch off.".into();
            }
            Action::TimeMachine => {
                self.magic.panel = Panel::Eras;
                self.status = "Tap a decade to send your photo back in time. Tap another to swap.".into();
            }
            Action::SmartCrop => {
                self.magic.panel = Panel::Crops;
                self.magic.crops = None;
                self.status = "Tap a suggestion to crop to it. Undo brings the whole photo back.".into();
            }
            Action::ColorMatch => {
                self.cancel_dialog();
                self.magic.panel = Panel::None;
                let original = self.doc.active_layer().pixels.clone();
                self.magic.matcher = Some(MatchDialog { original, reference: None, lut: None, strength: 1.0, shown: None });
                platform::pick_image(&self.inbox, Target::Reference, ctx);
            }
            Action::Recipe => {
                self.magic.panel = Panel::None;
                let mine = self.my_recipe();
                self.magic.recipe = Some(RecipeDialog { mine, input: String::new(), strength: 1.0 });
            }
            Action::SecretMessage => {
                self.magic.panel = Panel::None;
                let mode = if magic::has_message(&self.canvas).is_some() { SecretMode::Read } else { SecretMode::Hide };
                self.magic.secret = Some(SecretDialog { mode, text: String::new(), password: String::new(), result: None, done: false });
            }
            Action::LivingPhoto => {
                self.magic.panel = Panel::None;
                self.magic.living = Some(LivingDialog {
                    motion: Motion::Drift { left: false },
                    speed: 1.0,
                    frames: Vec::new(),
                    shown: None,
                    uses_selection: false,
                });
                self.status = if self.doc.selection.is_some() {
                    "Your selection will move. Pick how.".into()
                } else {
                    "Tip: select what should move first (magic wand or lasso). Otherwise the sky or water is guessed.".into()
                };
            }
            // A photo with a hidden message must stay PNG, or the message is lost.
            Action::Share if self.magic.secret_inside && platform::PHONE_FILES => self.deliver("png"),
            _ => return false,
        }
        true
    }

    /// Phone layout: the button on the fun bar.
    pub(super) fn magic_button(&mut self, ui: &mut egui::Ui) -> bool {
        ui.selectable_label(self.magic.panel != Panel::None, "✨ Magic").clicked()
    }

    /// New picture opened: forget everything, and check it for a hidden message.
    pub(super) fn magic_reset(&mut self) {
        self.magic = Magic::default();
        if let Some(locked) = magic::has_message(&self.doc.composite()) {
            self.magic.secret_inside = true;
            self.magic.secret = Some(SecretDialog {
                mode: SecretMode::Read,
                text: String::new(),
                password: String::new(),
                result: None,
                done: false,
            });
            self.status = if locked { "🔒 This photo has a locked secret message!" } else { "🔒 This photo has a secret message!" }.into();
        }
    }

    /// Put back anything being previewed.
    pub(super) fn cancel_magic(&mut self) {
        if let Some(m) = self.magic.matcher.take()
            && m.shown.is_some()
        {
            self.doc.active_layer_mut().pixels = m.original;
            self.full_refresh = true;
        }
    }

    /// A photo picked as the colour-match reference arrived.
    pub(super) fn receive_reference(&mut self, ctx: &Context, name: &str, bytes: &[u8]) {
        match crate::io::decode(bytes) {
            Ok(img) => {
                let img = small(&img, 512);
                if self.magic.matcher.is_none() {
                    let original = self.doc.active_layer().pixels.clone();
                    self.magic.matcher = Some(MatchDialog { original, reference: None, lut: None, strength: 1.0, shown: None });
                }
                let m = self.magic.matcher.as_mut().unwrap();
                m.lut = Some(magic::color_match(&m.original, &img));
                m.reference = Some(texture(ctx, "match-ref", &fun::cover(&small(&img, 160), 72, 72)));
                m.shown = None;
                self.status = "Colours matched! Adjust the strength, then tap Apply.".into();
            }
            Err(e) => self.status = format!("Could not open {name}: {e}"),
        }
    }

    /// The bar along the bottom (magic menu, timeline, decades, crops).
    pub(super) fn magic_panel(&mut self, ui: &mut egui::Ui) {
        let mut run = None;
        ui.horizontal(|ui| {
            if self.magic.panel != Panel::Menu && ui.button("‹ Magic").clicked() {
                self.magic.panel = Panel::Menu;
                self.magic.playing = None;
            }
            ui.strong(match self.magic.panel {
                Panel::Menu => "✨ Magic",
                Panel::Timeline => "⏪ Edit timeline",
                Panel::Eras => "⏳ Time machine",
                Panel::Crops => "✂ Smart crop",
                Panel::None => "",
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("✕").on_hover_text("Close").clicked() {
                    self.magic.panel = Panel::None;
                    self.magic.playing = None;
                }
            });
        });
        match self.magic.panel {
            Panel::Menu => {
                ui.horizontal_wrapped(|ui| {
                    for a in Self::magic_menu_items() {
                        if ui.button(egui::RichText::new(short_label(&a)).size(16.0)).clicked() {
                            run = Some(a);
                        }
                    }
                });
            }
            Panel::Timeline => self.timeline_ui(ui),
            Panel::Eras => self.eras_ui(ui),
            Panel::Crops => self.crops_ui(ui),
            Panel::None => {}
        }
        if let Some(a) = run {
            self.run(ui.ctx(), a);
        }
    }

    // ------------------------------------------------------------ timeline

    fn jump_to(&mut self, i: usize) {
        self.cancel_dialog();
        self.fun.placing = None;
        self.pending_crop = None;
        self.history.jump_to(i, &mut self.doc);
        self.full_refresh = true;
        let (labels, cur) = self.history.timeline();
        self.status = format!("Step {} of {}: {}", cur + 1, labels.len(), labels[cur]);
    }

    fn timeline_ui(&mut self, ui: &mut egui::Ui) {
        let (n, cur, label) = {
            let (labels, cur) = self.history.timeline();
            (labels.len(), cur, labels[cur].to_string())
        };
        if n < 2 {
            ui.label("Nothing to scrub through yet. Make a few edits, then come back here.");
            return;
        }
        let mut target = cur;
        ui.horizontal(|ui| {
            if ui.add_enabled(cur > 0, egui::Button::new("⏮")).on_hover_text("The original").clicked() {
                target = 0;
            }
            if ui.add_enabled(cur > 0, egui::Button::new("◀")).on_hover_text("Back one step").clicked() {
                target = cur - 1;
            }
            let playing = self.magic.playing.is_some();
            if ui.button(if playing { "⏸ Pause" } else { "▶ Play" }).clicked() {
                if playing {
                    self.magic.playing = None;
                } else {
                    if cur + 1 >= n {
                        target = 0;
                    }
                    self.magic.playing = Some(ui.input(|i| i.time));
                }
            }
            if ui.add_enabled(cur + 1 < n, egui::Button::new("▶|")).on_hover_text("Forward one step").clicked() {
                target = cur + 1;
            }
            if ui.add_enabled(cur + 1 < n, egui::Button::new("⏭")).on_hover_text("The latest version").clicked() {
                target = n - 1;
            }
            ui.label(format!("{} / {}", cur + 1, n));
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 16.0).max(120.0);
        let resp = ui.add(egui::Slider::new(&mut target, 0..=n - 1).show_value(false));
        if resp.dragged() {
            self.magic.playing = None;
        }
        ui.label(egui::RichText::new(label).weak());
        if let Some(last) = self.magic.playing {
            let now = ui.input(|i| i.time);
            if now - last > 0.6 {
                if cur + 1 < n {
                    target = target.max(cur + 1);
                    self.magic.playing = Some(now);
                } else {
                    self.magic.playing = None;
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        if target != cur {
            self.jump_to(target);
        }
    }

    // ------------------------------------------------------------ time machine

    fn era_valid(&self) -> bool {
        self.magic.era_applied.is_some_and(|(_, len)| {
            self.history.past.len() == len && self.history.future.is_empty() && self.history.current_label.starts_with("Time machine")
        })
    }

    fn eras_ui(&mut self, ui: &mut egui::Ui) {
        let applied = self.era_valid();
        if !applied {
            self.magic.era_applied = None;
        }
        let stale = self.magic.era_thumbs.as_ref().is_none_or(|(v, _)| *v != self.fun.version);
        if stale && !applied {
            let src = fun::cover(&small(&self.canvas, 400), 200, 200);
            let ctx = ui.ctx().clone();
            let thumbs = Era::ALL
                .iter()
                .map(|&e| {
                    let t = fun::cover(&e.apply(&src, self.magic.era_seed), 84, 84);
                    (e, texture(&ctx, &format!("era-{}", e.name()), &t))
                })
                .collect();
            self.magic.era_thumbs = Some((self.fun.version, thumbs));
        }
        let current = self.magic.era_applied.map(|(e, _)| e);
        let mut pick = None;
        egui::ScrollArea::horizontal().id_salt("eras_scroll").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some((_, thumbs)) = &self.magic.era_thumbs {
                    for (era, tex) in thumbs {
                        ui.vertical(|ui| {
                            let img = egui::Image::new(SizedTexture::new(tex.id(), vec2(64.0, 64.0))).corner_radius(8.0);
                            if ui.add(egui::Button::image(img).selected(current == Some(*era))).on_hover_text(era.blurb()).clicked() {
                                pick = Some(*era);
                            }
                            ui.small(era.name());
                        });
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            if let Some(e) = current {
                ui.label(egui::RichText::new(e.blurb()).weak());
                if ui.button("🎲 New wear").on_hover_text("Different scratches, dust or date").clicked() {
                    self.magic.era_seed = self.magic.era_seed.wrapping_add(1);
                    pick = Some(e);
                }
            } else {
                ui.label(egui::RichText::new("Each decade has its own colours, grain and wear.").weak());
            }
        });
        if let Some(e) = pick {
            self.apply_era(e);
        }
    }

    fn apply_era(&mut self, era: Era) {
        self.cancel_dialog();
        if self.era_valid() {
            // Swap decades rather than stacking them.
            self.history.discard_last(&mut self.doc);
        }
        let seed = self.magic.era_seed;
        let label = format!("Time machine: {}", era.name());
        self.edit(&label, |d| {
            let out = era.apply(&d.active_layer().pixels, seed);
            d.active_layer_mut().pixels = out;
        });
        self.magic.era_applied = Some((era, self.history.past.len()));
    }

    // ------------------------------------------------------------ smart crop

    fn crops_ui(&mut self, ui: &mut egui::Ui) {
        let stale = self.magic.crops.as_ref().is_none_or(|(v, _)| *v != self.fun.version);
        if stale {
            let (w, h) = (self.canvas.width(), self.canvas.height());
            let preview = small(&self.canvas, 360);
            let k = preview.width() as f32 / w as f32;
            let ctx = ui.ctx().clone();
            let list = CROP_SHAPES
                .iter()
                .map(|s| {
                    let r = magic::suggest_crop(&self.canvas, s.aspect_for(w, h));
                    let (px, py) = ((r.x as f32 * k) as u32, (r.y as f32 * k) as u32);
                    let pw = ((r.w as f32 * k) as u32).clamp(1, preview.width() - px.min(preview.width() - 1));
                    let ph = ((r.h as f32 * k) as u32).clamp(1, preview.height() - py.min(preview.height() - 1));
                    let thumb = image::imageops::crop_imm(&preview, px, py, pw, ph).to_image();
                    (s.name, r, texture(&ctx, &format!("crop-{}", s.name), &small(&thumb, 160)))
                })
                .collect();
            self.magic.crops = Some((self.fun.version, list));
        }
        let mut pick = None;
        egui::ScrollArea::horizontal().id_salt("crops_scroll").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some((_, list)) = &self.magic.crops {
                    for (name, r, tex) in list {
                        ui.vertical(|ui| {
                            let size = tex.size_vec2();
                            let k = 72.0 / size.y.max(1.0);
                            let img = egui::Image::new(SizedTexture::new(tex.id(), size * k)).corner_radius(6.0);
                            if ui.add(egui::Button::image(img)).on_hover_text(format!("{} × {} pixels", r.w, r.h)).clicked() {
                                pick = Some((*name, *r));
                            }
                            ui.small(*name);
                        });
                    }
                }
            });
        });
        if let Some((name, r)) = pick {
            self.cancel_dialog();
            self.edit(&format!("Smart crop: {name}"), |d| d.crop(r));
            self.fit_pending = true;
            self.magic.panel = Panel::None;
            self.status = format!("Cropped for {name}. Undo to get the whole photo back.");
        }
    }

    // ------------------------------------------------------------ recipe

    fn my_recipe(&self) -> Result<String, String> {
        let Some((orig, _)) = &self.original else { return Err("Open a photo first.".into()) };
        if orig.dimensions() != self.canvas.dimensions() {
            return Err("Recipe codes can't be made after cropping or resizing. Make the code first, then crop.".into());
        }
        let r = Recipe::learn(orig, &self.canvas).ok_or("Couldn't read the edits on this photo.")?;
        if r.is_identity() {
            return Err("You haven't changed the colours yet. Try 🎨 Filters or ⏳ Time machine first.".into());
        }
        Ok(r.to_code())
    }

    // ------------------------------------------------------------ windows

    pub(super) fn magic_windows(&mut self, ctx: &Context) {
        self.match_window(ctx);
        self.recipe_window(ctx);
        self.secret_window(ctx);
        self.living_window(ctx);
    }

    fn match_window(&mut self, ctx: &Context) {
        let Some(m) = &mut self.magic.matcher else { return };
        let (mut open, mut ok, mut cancel, mut pick) = (true, false, false, false);
        window(ctx, "🌈 Color match", &mut open, false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(t) = &m.reference {
                    ui.add(egui::Image::new(SizedTexture::new(t.id(), vec2(56.0, 56.0))).corner_radius(6.0));
                    ui.vertical(|ui| {
                        ui.label("Copying the colours of this photo.");
                        if ui.button("🖼 Pick another").clicked() {
                            pick = true;
                        }
                    });
                } else {
                    ui.vertical(|ui| {
                        ui.label("Pick a photo whose colours and mood you love. Yours will take on its look.");
                        if ui.button("🖼 Pick a photo").clicked() {
                            pick = true;
                        }
                    });
                }
            });
            if m.lut.is_some() {
                let mut s = m.strength * 100.0;
                if ui.add(egui::Slider::new(&mut s, 0.0..=100.0).suffix("%").text("Strength")).changed() {
                    m.strength = s / 100.0;
                }
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(m.lut.is_some(), egui::Button::new("✔ Apply")).clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        let busy = ctx.input(|i| i.pointer.any_down());
        if let Some(lut) = &m.lut
            && m.shown != Some(m.strength)
            && (!busy || ok)
        {
            self.doc.active_layer_mut().pixels = lut.apply(&m.original, m.strength);
            m.shown = Some(m.strength);
            self.full_refresh = true;
        }
        if pick {
            platform::pick_image(&self.inbox, Target::Reference, ctx);
        }
        if ok {
            let m = self.magic.matcher.take().unwrap();
            let mut before = self.doc.clone();
            before.active_layer_mut().pixels = m.original;
            self.history.push("Color match", &before);
            self.modified = true;
            self.status = "Color match".into();
        } else if cancel || !open {
            self.cancel_magic();
        }
    }

    fn recipe_window(&mut self, ctx: &Context) {
        let Some(r) = &mut self.magic.recipe else { return };
        if let Some(t) = platform::take_pasted() {
            r.input = t.trim().to_string();
        }
        let (mut open, mut apply, mut status) = (true, false, None);
        window(ctx, "📋 Recipe code", &mut open, true).show(ctx, |ui| {
            ui.strong("Share your look");
            match &r.mine {
                Ok(code) => {
                    ui.label("Send this code to a friend. Pasting it in their app gives their photo the same colours.");
                    let mut shown = code.as_str();
                    ui.add(egui::TextEdit::multiline(&mut shown).desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    ui.horizontal(|ui| {
                        if ui.button("📋 Copy").clicked() {
                            ui.ctx().copy_text(code.clone());
                            status = Some("Recipe code copied.".to_string());
                        }
                        if platform::PHONE_FILES && ui.button("📤 Send").clicked() && !platform::share_text(&format!("Try my photo look in Rust Photo Editor: {code}")) {
                            ui.ctx().copy_text(code.clone());
                            status = Some("Recipe code copied.".to_string());
                        }
                    });
                }
                Err(why) => {
                    ui.label(egui::RichText::new(why).weak());
                }
            }
            ui.separator();
            ui.strong("Use a friend's code");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut r.input).hint_text("RPE1-…").desired_width(200.0));
                if platform::IS_WEB && ui.button("📋 Paste").clicked() {
                    platform::paste_text("Paste the recipe code");
                }
            });
            let valid = Recipe::from_code(&r.input);
            if !r.input.trim().is_empty() && valid.is_none() {
                ui.colored_label(Color32::YELLOW, "That doesn't look like a recipe code.");
            }
            let mut s = r.strength * 100.0;
            if ui.add(egui::Slider::new(&mut s, 0.0..=100.0).suffix("%").text("Strength")).changed() {
                r.strength = s / 100.0;
            }
            if ui.add_enabled(valid.is_some(), egui::Button::new("✔ Apply to my photo")).clicked() {
                apply = true;
            }
        });
        if let Some(s) = status {
            self.status = s;
        }
        if apply && let Some(recipe) = Recipe::from_code(&r.input) {
            let strength = r.strength;
            self.magic.recipe = None;
            self.cancel_dialog();
            self.edit("Recipe", |d| {
                let out = recipe.apply(&d.active_layer().pixels, strength);
                d.active_layer_mut().pixels = out;
            });
            self.status = "Recipe applied!".into();
        } else if !open {
            self.magic.recipe = None;
        }
    }

    fn secret_window(&mut self, ctx: &Context) {
        let Some(s) = &mut self.magic.secret else { return };
        let capacity = magic::secret_capacity(&self.canvas);
        let (mut open, mut hide, mut read, mut share) = (true, false, false, false);
        window(ctx, "🔒 Secret message", &mut open, true).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.mode, SecretMode::Hide, "✍ Hide a message");
                ui.selectable_value(&mut s.mode, SecretMode::Read, "🔓 Read a message");
            });
            match s.mode {
                SecretMode::Hide if s.done => {
                    ui.label("Hidden! The photo looks the same, but your message is inside.");
                    ui.label(egui::RichText::new("Share it as PNG to keep the message (JPEG would wipe it). Friends read it with 🔒 Secret message in this app.").weak());
                    if ui.button(egui::RichText::new("📤 Share PNG").size(18.0)).clicked() {
                        share = true;
                    }
                }
                SecretMode::Hide => {
                    ui.label("Type a message to tuck inside the photo's pixels. Nobody will see it.");
                    ui.add(egui::TextEdit::multiline(&mut s.text).desired_rows(3).desired_width(f32::INFINITY).hint_text("Your secret…"));
                    ui.horizontal(|ui| {
                        ui.label("Password");
                        ui.add(egui::TextEdit::singleline(&mut s.password).password(true).hint_text("optional").desired_width(140.0));
                    });
                    let room = if capacity > 5000 { "Plenty of room.".to_string() } else { format!("{} of {} letters used", s.text.len(), capacity) };
                    ui.label(egui::RichText::new(room).weak());
                    if ui.add_enabled(!s.text.is_empty(), egui::Button::new("🔒 Hide it")).clicked() {
                        hide = true;
                    }
                }
                SecretMode::Read => {
                    let found = magic::has_message(&self.canvas);
                    match found {
                        None => {
                            ui.label("This photo has no hidden message.");
                        }
                        Some(locked) => {
                            ui.label(if locked { "This photo has a locked message. Type the password." } else { "This photo has a hidden message!" });
                            if locked {
                                ui.add(egui::TextEdit::singleline(&mut s.password).password(true).hint_text("password"));
                            }
                            if ui.button("🔓 Read it").clicked() {
                                read = true;
                            }
                        }
                    }
                    match &s.result {
                        Some(Ok(text)) => {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.add(egui::Label::new(egui::RichText::new(text).size(17.0)).selectable(true));
                            });
                        }
                        Some(Err(e)) => {
                            ui.colored_label(Color32::YELLOW, e);
                        }
                        None => {}
                    }
                }
            }
        });
        if read {
            s.result = Some(magic::reveal_message(&self.canvas, &s.password).map_err(|e| e.to_string()));
        }
        if hide {
            let img = self.doc.composite();
            match magic::hide_message(&img, &s.text, &s.password) {
                Ok(out) => {
                    s.done = true;
                    s.text.clear();
                    self.cancel_dialog();
                    self.edit("Hide a secret message", |d| {
                        d.layers = vec![Layer::from_image("Background", out)];
                        d.active = 0;
                    });
                    self.magic.secret_inside = true;
                    self.status = "Message hidden. Share it as PNG to keep it.".into();
                }
                Err(e) => self.status = e.to_string(),
            }
        }
        if share {
            if platform::PHONE_FILES {
                self.deliver("png");
            } else {
                self.run(ctx, Action::Export);
            }
        }
        if !open {
            self.magic.secret = None;
        }
    }

    fn living_window(&mut self, ctx: &Context) {
        let Some(l) = &mut self.magic.living else { return };
        let (mut open, mut save, mut close) = (true, false, false);
        let has_sel = self.doc.selection.is_some();
        window(ctx, "🎞 Living photo", &mut open, false).show(ctx, |ui| {
            if !l.frames.is_empty() {
                let i = ((ui.input(|i| i.time) * 12.0) as usize) % l.frames.len();
                let t = &l.frames[i];
                let size = t.size_vec2();
                let k = (ui.available_width() / size.x).min(200.0 / size.y);
                ui.vertical_centered(|ui| ui.add(egui::Image::new(SizedTexture::new(t.id(), size * k)).corner_radius(6.0)));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
            }
            ui.horizontal_wrapped(|ui| {
                for m in Motion::ALL {
                    ui.selectable_value(&mut l.motion, m, m.name());
                }
            });
            ui.add(egui::Slider::new(&mut l.speed, 0.3..=2.5).text("Speed"));
            ui.label(
                egui::RichText::new(if l.uses_selection || has_sel {
                    "Moving: your selection."
                } else {
                    "Moving: a guess at the sky or water. Select an area first to choose."
                })
                .weak(),
            );
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new("📤 Save looping GIF").size(16.0)).clicked() {
                    save = true;
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        let want = (l.motion, l.speed, self.fun.version);
        let busy = ctx.input(|i| i.pointer.any_down());
        if l.shown != Some(want) && !busy {
            let base = small(&self.canvas, 280);
            let frames = living_for(&base, self.doc.selection.as_ref(), l.motion, l.speed, 16);
            l.frames = frames.iter().enumerate().map(|(i, f)| texture(ctx, &format!("living-{i}"), f)).collect();
            l.shown = Some(want);
            l.uses_selection = has_sel;
        }
        if save {
            let (motion, speed) = (l.motion, l.speed);
            let base = small(&self.canvas, 540);
            let frames = living_for(&base, self.doc.selection.as_ref(), motion, speed, 24);
            match magic::encode_gif(&frames, 83) {
                Ok(bytes) => self.save_bytes(&format!("{}-living.gif", self.name), &bytes),
                Err(e) => self.status = format!("Couldn't make the GIF: {e}"),
            }
        }
        if !open || close {
            self.magic.living = None;
        }
    }

    /// Hand a finished file to the user (Share sheet on iPhone, Save dialog on desktop).
    fn save_bytes(&mut self, file: &str, bytes: &[u8]) {
        #[cfg(any(target_arch = "wasm32", target_os = "ios"))]
        {
            self.status = match platform::deliver(file, bytes) {
                Ok(()) => format!("Saved {file}"),
                Err(e) => format!("Save failed: {e}"),
            };
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
        if let Some(p) = rfd::FileDialog::new().set_file_name(file).save_file() {
            self.status = match std::fs::write(&p, bytes) {
                Ok(()) => format!("Saved {}", p.display()),
                Err(e) => format!("Save failed: {e}"),
            };
        }
    }
}

/// Living-photo frames for `base`, moving the selection (scaled down) or a guessed area.
fn living_for(base: &RgbaImage, selection: Option<&image::GrayImage>, motion: Motion, speed: f32, n: usize) -> Vec<RgbaImage> {
    let (w, h) = base.dimensions();
    let mask = match selection {
        Some(s) => image::imageops::resize(s, w, h, image::imageops::FilterType::Triangle),
        None => magic::default_motion_mask(base, motion),
    };
    magic::living_frames(base, &mask, motion, speed, n)
}

/// Button text for the magic menu on phones.
fn short_label(a: &Action) -> &'static str {
    match a {
        Action::Timeline => "⏪ Timeline",
        Action::TimeMachine => "⏳ Time machine",
        Action::ColorMatch => "🌈 Color match",
        Action::SmartCrop => "✂ Smart crop",
        Action::Recipe => "📋 Recipe code",
        Action::SecretMessage => "🔒 Secret message",
        Action::LivingPhoto => "🎞 Living photo",
        _ => "",
    }
}
