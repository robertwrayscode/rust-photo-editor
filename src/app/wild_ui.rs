//! The "🤪 Wild" features: tilt to paint, shake to remix, talk to edit, photo to
//! music, glitch art, 3D pop, photo mosaic and ghost mode. The maths is in
//! `crate::wild`; this file is the buttons, windows and canvas modes.

use super::fun_ui::{small, swatches, texture, window};
use super::{Action, PhotoApp};
use crate::{
    adjust, fun,
    magic,
    platform::{self, MotionStatus, Target},
    wild::{self, Drip, PopLayers, Remix, Tile, Tune, Voice},
};
use eframe::egui::{self, Color32, Context, Pos2, Sense, TextureHandle, load::SizedTexture, pos2, vec2};
use image::{GrayImage, RgbaImage};

/// What the Wild strip at the bottom shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    None,
    Menu,
    Glitch,
    Renner,
    Terrell,
    Wray,
    Hollis,
    Remix,
    Drip,
    Pop,
}

/// Tilt-to-paint mode: wet paint on its own layer.
pub(super) struct DripMode {
    layer: usize,
    drips: Vec<Drip>,
    color: [u8; 4],
    rainbow: bool,
    size: f32,
    /// "Down" when there are no motion sensors (set with buttons).
    manual: (f32, f32),
    last: Option<(f32, f32)>,
    travelled: f32,
    seed: u32,
}

/// 3D pop mode: the photo split into layers that slide when the phone tilts.
pub(super) struct PopMode {
    back: TextureHandle,
    front: TextureHandle,
    shadow: TextureHandle,
    aspect: f32,
    depth: f32,
    tilt: (f32, f32),
    /// The phone's angle when 3D pop started counts as "straight".
    rest: Option<(f32, f32)>,
    /// Being tilted with a finger (no sensors, or the user prefers it).
    finger: Option<(f32, f32)>,
}

struct VoiceDialog {
    text: String,
    heard: Vec<String>,
    note: String,
}

struct MusicDialog {
    tune: Tune,
    wav: Vec<u8>,
}

struct MosaicDialog {
    tiles: Vec<Tile>,
    own: bool,
    across: u32,
    tint: f32,
    preview: Option<TextureHandle>,
    shown: Option<(usize, u32, u32, u64)>,
}

struct GhostDialog {
    photo: Option<(RgbaImage, GrayImage)>,
    layer: Option<usize>,
    past_len: usize,
    opacity: f32,
    person_only: bool,
    glow: bool,
    shown: Option<(u32, bool, bool)>,
}

pub(super) struct Wild {
    pub panel: Panel,
    glitch_amount: f32,
    glitch_seed: u32,
    /// Undo depth right after the last glitch / remix (so the next one swaps it).
    glitch_applied: Option<usize>,
    renner: wild::PlankStyle,
    renner_seed: u32,
    renner_applied: Option<usize>,
    terrell: wild::TerrellStyle,
    terrell_seed: u32,
    terrell_applied: Option<usize>,
    wray: wild::WrayStyle,
    wray_seed: u32,
    wray_applied: Option<usize>,
    hollis: wild::HollisStyle,
    hollis_seed: u32,
    hollis_applied: Option<usize>,
    remix_seed: u32,
    remix_applied: Option<(String, usize)>,
    /// Shakes remix the photo once "Shake to remix" has been switched on.
    shake_on: bool,
    shakes_seen: Option<u32>,
    pub(super) drip: Option<DripMode>,
    pub(super) pop: Option<PopMode>,
    voice: Option<VoiceDialog>,
    music: Option<MusicDialog>,
    mosaic: Option<MosaicDialog>,
    ghost: Option<GhostDialog>,
    last_motion: Option<MotionStatus>,
}

impl Default for Wild {
    fn default() -> Self {
        Self {
            panel: Panel::None,
            glitch_amount: 0.5,
            glitch_seed: 1,
            glitch_applied: None,
            renner: wild::PlankStyle::default(),
            renner_seed: 1,
            renner_applied: None,
            terrell: wild::TerrellStyle::default(),
            terrell_seed: 1,
            terrell_applied: None,
            wray: wild::WrayStyle::default(),
            wray_seed: 1,
            wray_applied: None,
            hollis: wild::HollisStyle::default(),
            hollis_seed: 1,
            hollis_applied: None,
            remix_seed: 1,
            remix_applied: None,
            shake_on: false,
            shakes_seen: None,
            drip: None,
            pop: None,
            voice: None,
            music: None,
            mosaic: None,
            ghost: None,
            last_motion: None,
        }
    }
}

/// Rainbow colour for time `t` (seconds).
fn rainbow(t: f32) -> [u8; 3] {
    let c = adjust::hsl_to_rgb([(t * 0.15).fract(), 0.9, 0.55]);
    [(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8]
}

impl PhotoApp {
    pub(super) fn wild_menu_items() -> Vec<Action> {
        vec![
            Action::TiltPaint,
            Action::ShakeRemix,
            Action::TalkEdit,
            Action::PhotoMusic,
            Action::Glitch,
            Action::Pop3d,
            Action::Mosaic,
            Action::Ghost,
            Action::Hollis,
            Action::Planks,
            Action::Terrell,
            Action::Wray,
        ]
    }

    /// Run one of the wild actions. Returns false if `a` isn't one of them.
    pub(super) fn run_wild(&mut self, ctx: &Context, a: &Action) -> bool {
        // Leaving a canvas mode by opening something else.
        if !matches!(a, Action::Wild | Action::Undo | Action::Redo | Action::ZoomIn | Action::ZoomOut | Action::Fit) {
            if !matches!(a, Action::TiltPaint) {
                self.wild.drip = None;
            }
            if !matches!(a, Action::Pop3d) {
                self.wild.pop = None;
            }
        }
        match a {
            Action::Wild => {
                self.wild.panel = if self.wild.panel == Panel::None { Panel::Menu } else { Panel::None };
                self.wild.drip = None;
                self.wild.pop = None;
                self.magic.panel = Default::default();
                self.fun.tray = Default::default();
            }
            Action::Magic => {
                self.wild.panel = Panel::None;
                return false;
            }
            Action::Glitch => {
                self.wild.panel = Panel::Glitch;
                self.wild.glitch_seed = platform::random_seed();
                self.wild.glitch_applied = None;
                self.apply_glitch();
            }
            Action::ShakeRemix => {
                self.wild.panel = Panel::Remix;
                self.wild.shake_on = true;
                platform::motion_start();
                self.wild.shakes_seen = None;
                self.remix();
            }
            Action::TiltPaint => {
                self.cancel_dialog();
                self.wild.panel = Panel::Drip;
                platform::motion_start();
                self.edit("Tilt paint layer", |d| {
                    d.add_layer();
                    let i = d.active;
                    d.layers[i].name = "Wet paint".into();
                });
                let short = self.doc.width.min(self.doc.height) as f32;
                self.wild.drip = Some(DripMode {
                    layer: self.doc.active,
                    drips: Vec::new(),
                    color: [235, 50, 60, 255],
                    rainbow: true,
                    size: (short / 40.0).max(6.0).round(),
                    manual: (0.0, 1.0),
                    last: None,
                    travelled: 0.0,
                    seed: 1,
                });
                self.status = "Ibsen effect: paint with your finger, then tilt your phone and the wet paint runs downhill!".into();
            }
            Action::Pop3d => {
                self.cancel_dialog();
                self.wild.panel = Panel::Pop;
                platform::motion_start();
                self.start_pop(ctx);
            }
            Action::TalkEdit => {
                self.wild.panel = Panel::None;
                // Listening starts from the 🎤 tap itself: iPhones won't allow it otherwise.
                let note = if platform::speech_supported() { "Tap 🎤 Speak, then say what you want." } else { "" };
                self.wild.voice = Some(VoiceDialog { text: String::new(), heard: Vec::new(), note: note.into() });
            }
            Action::PhotoMusic => {
                self.wild.panel = Panel::None;
                let tune = wild::compose(&small(&self.canvas, 800));
                let wav = wild::render_wav(&tune);
                if platform::CAN_PLAY_SOUND {
                    platform::sound_play(&wav);
                }
                self.status = format!("🎵 Your photo's song: {}", tune.mood);
                self.wild.music = Some(MusicDialog { tune, wav });
            }
            Action::Mosaic => {
                self.cancel_dialog();
                self.wild.panel = Panel::None;
                self.wild.mosaic = Some(MosaicDialog { tiles: Vec::new(), own: false, across: 40, tint: 0.5, preview: None, shown: None });
                platform::pick_image(&self.inbox, Target::Mosaic, ctx);
                self.status = "Pick lots of photos (20 or more looks best). They become the tiles.".into();
            }
            Action::Hollis => {
                self.wild.panel = Panel::Hollis;
                self.wild.hollis_seed = platform::random_seed();
                self.wild.hollis_applied = None;
                self.apply_hollis();
                self.status = "🟣 Hollis effect! Pick a layout, or 🎲 for a new design. 🟣 Hollis Dot adds a small dot of paint.".into();
            }
            Action::Terrell => {
                self.wild.panel = Panel::Terrell;
                self.wild.terrell_seed = platform::random_seed();
                self.wild.terrell_applied = None;
                self.apply_terrell();
                self.status = "🖌 Terrell effect! Try the sliders, or 🎲 to paint it again differently.".into();
            }
            Action::Wray => {
                self.wild.panel = Panel::Wray;
                self.wild.wray_seed = platform::random_seed();
                self.wild.wray_applied = None;
                self.apply_wray();
                self.status = "🌀 Wray effect! Try the sliders, or 🎲 to paint it again differently.".into();
            }
            Action::Planks => {
                self.wild.panel = Panel::Renner;
                self.wild.renner_seed = platform::random_seed();
                self.wild.renner_applied = None;
                self.apply_renner();
                self.status = "🪵 Renner effect! Pick Wall, Slats or Patchwork, or 🪵 On photo for planks nailed on top.".into();
            }
            Action::Ghost => {
                self.cancel_dialog();
                self.wild.panel = Panel::None;
                self.wild.ghost =
                    Some(GhostDialog { photo: None, layer: None, past_len: 0, opacity: 0.55, person_only: true, glow: true, shown: None });
                platform::pick_image(&self.inbox, Target::Ghost, ctx);
                self.status = "Pick the photo with the person who should appear as a ghost.".into();
            }
            _ => return false,
        }
        true
    }

    /// Phone layout: the button on the fun bar.
    pub(super) fn wild_button(&mut self, ui: &mut egui::Ui) -> bool {
        ui.selectable_label(self.wild.panel != Panel::None, "🤪 Wild").clicked()
    }

    /// New picture opened: stop every mode.
    pub(super) fn wild_reset(&mut self) {
        platform::sound_stop();
        let shake_on = self.wild.shake_on;
        self.wild = Wild { shake_on, ..Wild::default() };
    }

    /// Every frame: shakes, voice results, music playhead, motion messages.
    pub(super) fn wild_update(&mut self, ctx: &Context) {
        let motion = platform::motion();
        let needs_motion = self.wild.shake_on || self.wild.drip.is_some() || self.wild.pop.is_some();
        if needs_motion && self.wild.last_motion != Some(motion.status) {
            self.wild.last_motion = Some(motion.status);
            match motion.status {
                MotionStatus::NeedTap => self.status = "Tap anywhere once more so your iPhone can ask about motion sensors.".into(),
                MotionStatus::Denied => {
                    self.status = "Motion sensors are blocked, so use the on-screen buttons. To be asked again, remove the app icon and add it to the Home Screen again.".into()
                }
                MotionStatus::Unavailable if self.wild.drip.is_some() => self.status = "No tilt sensor here: use the arrow buttons to tilt the paint.".into(),
                MotionStatus::Unavailable if self.wild.pop.is_some() => self.status = "No tilt sensor here: drag on the photo to tilt it.".into(),
                MotionStatus::On if self.wild.drip.is_some() => self.status = "Tilt your phone to make the paint run!".into(),
                _ => {}
            }
        }
        // Shake to remix (not while painting or in 3D, where tilting is the point).
        if self.wild.shake_on && motion.status == MotionStatus::On {
            let seen = *self.wild.shakes_seen.get_or_insert(motion.shakes);
            if motion.shakes != seen {
                self.wild.shakes_seen = Some(motion.shakes);
                if self.wild.drip.is_none() && self.wild.pop.is_none() && self.modal.is_none() {
                    self.remix();
                }
            }
        }
        if self.wild.voice.is_some() {
            let s = platform::speech_poll();
            if let Some(v) = &mut self.wild.voice {
                if s.listening {
                    v.note = if s.partial.is_empty() { "Listening… say what you want.".into() } else { format!("“{}”", s.partial) };
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                if let Some(e) = s.error {
                    v.note = match e.as_str() {
                        "no-speech" | "timeout" => "I didn't catch that. Tap 🎤 and try again, or tap the box and use the 🎤 on your keyboard.".into(),
                        "aborted" => String::new(),
                        "not-allowed" | "service-not-allowed" => {
                            "Voice isn't allowed here. Tap the box below and use the 🎤 on your keyboard instead.".into()
                        }
                        _ => format!("Voice stopped ({e}). You can type instead, or use the 🎤 on your keyboard."),
                    };
                }
                if !s.listening && v.note.starts_with("Listening") {
                    v.note.clear();
                }
            }
            if let Some(text) = s.heard {
                self.do_voice(ctx, &text);
            }
        }
        if let Some(e) = self.wild.music.as_ref().and_then(|_| platform::sound_error()) {
            self.status = format!("Couldn't play sound ({e}). Tap ▶ Play. Check the volume and that the phone isn't on silent.");
            platform::sound_stop();
        }
        if self.wild.music.is_some() && platform::sound_time().is_some() {
            ctx.request_repaint();
        }
    }

    // ------------------------------------------------------------ bottom strip

    pub(super) fn wild_panel(&mut self, ui: &mut egui::Ui) {
        let mut run = None;
        ui.horizontal(|ui| {
            if self.wild.panel != Panel::Menu && ui.button("‹ Wild").clicked() {
                self.wild.panel = Panel::Menu;
                self.wild.drip = None;
                self.wild.pop = None;
            }
            ui.strong(match self.wild.panel {
                Panel::Menu => "🤪 Wild",
                Panel::Glitch => "👾 Glitch art",
                Panel::Renner => "🪵 Renner effect",
                Panel::Terrell => "🖌 Terrell effect",
                Panel::Wray => "🌀 Wray effect",
                Panel::Hollis => "🟣 Hollis effect",
                Panel::Remix => "🎲 Shake to remix",
                Panel::Drip => "🎨 Ibsen effect",
                Panel::Pop => "🕶 3D pop",
                Panel::None => "",
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("✕").on_hover_text("Close").clicked() {
                    self.wild.panel = Panel::None;
                    self.wild.drip = None;
                    self.wild.pop = None;
                }
            });
        });
        match self.wild.panel {
            Panel::Menu => {
                ui.horizontal_wrapped(|ui| {
                    for a in Self::wild_menu_items() {
                        if ui.button(egui::RichText::new(short_label(&a)).size(16.0)).clicked() {
                            run = Some(a);
                        }
                    }
                });
            }
            Panel::Glitch => self.glitch_ui(ui),
            Panel::Renner => self.renner_ui(ui),
            Panel::Terrell => self.terrell_ui(ui),
            Panel::Wray => self.wray_ui(ui),
            Panel::Hollis => self.hollis_ui(ui),
            Panel::Remix => self.remix_ui(ui),
            Panel::Drip => self.drip_ui(ui),
            Panel::Pop => self.pop_ui(ui),
            Panel::None => {}
        }
        if let Some(a) = run {
            self.run(ui.ctx(), a);
        }
    }

    /// Is the last undo step still the glitch/remix we made (so a new one should replace it)?
    fn last_is(&self, depth: Option<usize>, prefix: &str) -> bool {
        depth.is_some_and(|len| self.history.past.len() == len && self.history.future.is_empty() && self.history.current_label.starts_with(prefix))
    }

    // ------------------------------------------------------------ glitch

    fn apply_glitch(&mut self) {
        self.cancel_dialog();
        if self.last_is(self.wild.glitch_applied, "Glitch") {
            self.history.discard_last(&mut self.doc);
        }
        let (amount, seed) = (self.wild.glitch_amount, self.wild.glitch_seed);
        self.edit("Glitch art", |d| d.apply_to_active(|img| wild::glitch(img, amount, seed)));
        self.wild.glitch_applied = Some(self.history.past.len());
    }

    fn glitch_ui(&mut self, ui: &mut egui::Ui) {
        let mut again = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 190.0).clamp(100.0, 300.0);
            let r = ui.add(egui::Slider::new(&mut self.wild.glitch_amount, 0.05..=1.0).show_value(false).text("Chaos"));
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                again = true;
            }
            if ui.button(egui::RichText::new("🎲 Glitch again").size(16.0)).clicked() {
                self.wild.glitch_seed = self.wild.glitch_seed.wrapping_add(1);
                again = true;
            }
        });
        ui.label(egui::RichText::new("Every tap scrambles it differently. Undo brings the clean photo back.").weak());
        if again {
            self.apply_glitch();
        }
    }

    // ------------------------------------------------------------ Renner effect (planks)

    fn apply_renner(&mut self) {
        self.cancel_dialog();
        if self.last_is(self.wild.renner_applied, "Renner") {
            self.history.discard_last(&mut self.doc);
        }
        let (seed, style) = (self.wild.renner_seed, self.wild.renner);
        self.edit("Renner effect", |d| d.apply_to_active(|img| wild::planks(img, seed, style)));
        self.wild.renner_applied = Some(self.history.past.len());
    }

    fn renner_ui(&mut self, ui: &mut egui::Ui) {
        let mut again = false;
        let mut keep = false;
        let style = &mut self.wild.renner;
        egui::ScrollArea::horizontal().id_salt("renner_layouts").show(ui, |ui| {
            ui.horizontal(|ui| {
                for l in wild::RennerLayout::ALL {
                    if ui.selectable_label(style.layout == l, l.name()).clicked() && style.layout != l {
                        style.layout = l;
                        again = true;
                    }
                }
            });
        });
        let on_photo = style.layout == wild::RennerLayout::Boards;
        if on_photo {
            egui::ScrollArea::horizontal().id_salt("renner_dirs").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for d in wild::BoardDir::ALL {
                        if ui.selectable_label(style.dir == d, d.name()).clicked() && style.dir != d {
                            style.dir = d;
                            again = true;
                        }
                    }
                });
            });
        }
        let mut slider = |r: egui::Response| {
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                again = true;
            }
        };
        let width = ((ui.available_width() - 160.0) / 2.0).clamp(60.0, 160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = width;
            slider(ui.add(egui::Slider::new(&mut style.thickness, 0.0..=1.0).show_value(false).text("Thick")));
            slider(ui.add(egui::Slider::new(&mut style.age, 0.0..=1.0).show_value(false).text("Old")));
        });
        if on_photo {
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = width;
                slider(ui.add(egui::Slider::new(&mut style.count, 1..=8).text("Boards")));
            });
        } else {
            ui.horizontal(|ui| {
                if ui.selectable_label(style.painting_colors, "🎨 Paint colours").clicked() && !style.painting_colors {
                    style.painting_colors = true;
                    again = true;
                }
                if ui.selectable_label(!style.painting_colors, "📷 Photo colours").clicked() && style.painting_colors {
                    style.painting_colors = false;
                    again = true;
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button(egui::RichText::new("🎲 New boards").size(16.0)).on_hover_text("Same settings, new colours and places").clicked() {
                self.wild.renner_seed = platform::random_seed();
                again = true;
            }
            if on_photo && ui.button("✔ Keep").on_hover_text("Keep these and nail more on top").clicked() {
                keep = true;
            }
        });
        if keep {
            self.wild.renner_applied = None;
            self.wild.renner_seed = platform::random_seed();
            self.status = "Kept! Tap 🎲 New boards to nail more on top.".into();
        }
        if again {
            self.apply_renner();
        }
    }

    // ------------------------------------------------------------ Hollis effect (geometric painting)

    fn apply_hollis(&mut self) {
        self.cancel_dialog();
        if self.last_is(self.wild.hollis_applied, "Hollis effect") {
            self.history.discard_last(&mut self.doc);
        }
        let (seed, style) = (self.wild.hollis_seed, self.wild.hollis);
        self.edit("Hollis effect", |d| d.apply_to_active(|img| wild::hollis(img, seed, style)));
        self.wild.hollis_applied = Some(self.history.past.len());
    }

    fn hollis_ui(&mut self, ui: &mut egui::Ui) {
        let mut again = false;
        let mut splat = false;
        let style = &mut self.wild.hollis;
        egui::ScrollArea::horizontal().id_salt("hollis_layouts").show(ui, |ui| {
            ui.horizontal(|ui| {
                for l in wild::HollisLayout::ALL {
                    if ui.selectable_label(style.layout == l, l.name()).clicked() && style.layout != l {
                        style.layout = l;
                        again = true;
                    }
                }
                if ui.selectable_label(style.painting_colors, "🎨 Bold").on_hover_text("Bold painting colours").clicked() {
                    style.painting_colors = !style.painting_colors;
                    again = true;
                }
            });
        });
        let mut slider = |r: egui::Response| {
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                again = true;
            }
        };
        let width = ((ui.available_width() - 160.0) / 2.0).clamp(60.0, 160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = width;
            slider(ui.add(egui::Slider::new(&mut style.photo, 0.0..=1.0).show_value(false).text("Photo")));
            slider(ui.add(egui::Slider::new(&mut style.wear, 0.0..=1.0).show_value(false).text("Worn")));
        });
        ui.horizontal(|ui| {
            if ui.button(egui::RichText::new("🎲 New design").size(16.0)).clicked() {
                self.wild.hollis_seed = platform::random_seed();
                again = true;
            }
            if ui.button(egui::RichText::new("🟣 Hollis Dot").size(16.0)).on_hover_text("Put a small dot of paint on it").clicked() {
                splat = true;
            }
        });
        if again {
            self.apply_hollis();
        }
        if splat {
            self.cancel_dialog();
            let seed = platform::random_seed();
            self.edit("Hollis Dot", |d| d.apply_to_active(|img| wild::hollis_spot(img, seed)));
            self.status = "🟣 Hollis Dot! Tap again for another, or Undo to remove it.".into();
        }
    }

    // ------------------------------------------------------------ Terrell effect (loose painting)

    fn apply_terrell(&mut self) {
        self.cancel_dialog();
        if self.last_is(self.wild.terrell_applied, "Terrell") {
            self.history.discard_last(&mut self.doc);
        }
        let (seed, style) = (self.wild.terrell_seed, self.wild.terrell);
        self.edit("Terrell effect", |d| d.apply_to_active(|img| wild::terrell(img, seed, style)));
        self.wild.terrell_applied = Some(self.history.past.len());
    }

    fn terrell_ui(&mut self, ui: &mut egui::Ui) {
        let mut again = false;
        let style = &mut self.wild.terrell;
        let mut slider = |r: egui::Response| {
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                again = true;
            }
        };
        let width = ((ui.available_width() - 160.0) / 2.0).clamp(60.0, 160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = width;
            slider(ui.add(egui::Slider::new(&mut style.wild, 0.0..=1.0).show_value(false).text("Wild")));
            slider(ui.add(egui::Slider::new(&mut style.ink, 0.0..=1.0).show_value(false).text("Ink")));
        });
        ui.horizontal(|ui| {
            if ui.selectable_label(style.painting_colors, "🎨 Painting colours").clicked() && !style.painting_colors {
                style.painting_colors = true;
                again = true;
            }
            if ui.selectable_label(!style.painting_colors, "📷 Photo colours").clicked() && style.painting_colors {
                style.painting_colors = false;
                again = true;
            }
        });
        if ui.button(egui::RichText::new("🎲 Paint it again").size(16.0)).clicked() {
            self.wild.terrell_seed = platform::random_seed();
            again = true;
        }
        if again {
            self.apply_terrell();
        }
    }

    // ------------------------------------------------------------ Wray effect (thick knife painting)

    fn apply_wray(&mut self) {
        self.cancel_dialog();
        if self.last_is(self.wild.wray_applied, "Wray") {
            self.history.discard_last(&mut self.doc);
        }
        let (seed, style) = (self.wild.wray_seed, self.wild.wray);
        self.edit("Wray effect", |d| d.apply_to_active(|img| wild::wray(img, seed, style)));
        self.wild.wray_applied = Some(self.history.past.len());
    }

    fn wray_ui(&mut self, ui: &mut egui::Ui) {
        let mut again = false;
        let style = &mut self.wild.wray;
        let mut slider = |r: egui::Response| {
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                again = true;
            }
        };
        let width = ((ui.available_width() - 160.0) / 2.0).clamp(60.0, 160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = width;
            slider(ui.add(egui::Slider::new(&mut style.wild, 0.0..=1.0).show_value(false).text("Wild")));
            slider(ui.add(egui::Slider::new(&mut style.lines, 0.0..=1.0).show_value(false).text("Lines")));
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = width;
            slider(ui.add(egui::Slider::new(&mut style.dabs, 0.0..=1.0).show_value(false).text("Dabs")));
        });
        ui.horizontal(|ui| {
            if ui.selectable_label(style.painting_colors, "🎨 Painting colours").clicked() && !style.painting_colors {
                style.painting_colors = true;
                again = true;
            }
            if ui.selectable_label(!style.painting_colors, "📷 Photo colours").clicked() && style.painting_colors {
                style.painting_colors = false;
                again = true;
            }
        });
        if ui.button(egui::RichText::new("🎲 Paint it again").size(16.0)).clicked() {
            self.wild.wray_seed = platform::random_seed();
            again = true;
        }
        if again {
            self.apply_wray();
        }
    }

    // ------------------------------------------------------------ remix

    fn remix(&mut self) {
        self.cancel_dialog();
        if self.last_is(self.wild.remix_applied.as_ref().map(|r| r.1), "Remix") {
            self.history.discard_last(&mut self.doc);
        }
        self.wild.remix_seed = platform::random_seed();
        let r = Remix::random(self.wild.remix_seed);
        let label = format!("Remix: {}", r.name);
        self.edit(&label, |d| d.apply_to_active(|img| r.apply(img)));
        self.status = format!("🎲 {}! Shake again (or tap Remix) for another. Undo goes back.", r.name);
        self.wild.remix_applied = Some((r.name, self.history.past.len()));
    }

    fn remix_ui(&mut self, ui: &mut egui::Ui) {
        let m = platform::motion();
        let mut go = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button(egui::RichText::new("🎲 Remix").size(18.0)).clicked() {
                go = true;
            }
            if let Some((name, _)) = &self.wild.remix_applied {
                ui.label(egui::RichText::new(format!("Now: {name}")).strong());
            }
            if ui.button("✔ Keep it").clicked() {
                self.wild.remix_applied = None;
                self.status = "Kept! Shake again to remix on top of it.".into();
            }
        });
        ui.label(
            egui::RichText::new(match m.status {
                MotionStatus::On => "📳 Shake your phone for a new style, any time.",
                MotionStatus::Asking => "Waiting for permission to use motion…",
                MotionStatus::NeedTap => "Tap anywhere once more so your iPhone can ask about motion.",
                MotionStatus::Denied => "Shaking is blocked, so tap 🎲 Remix instead.",
                _ => "No shake sensor here: tap 🎲 Remix instead.",
            })
            .weak(),
        );
        if go {
            self.remix();
        }
    }

    // ------------------------------------------------------------ tilt to paint

    fn drip_ui(&mut self, ui: &mut egui::Ui) {
        let status = platform::motion().status;
        let Some(d) = &mut self.wild.drip else {
            ui.label("Tap 🎨 Ibsen effect in the Wild menu to start.");
            return;
        };
        let mut splash = false;
        let mut done = false;
        egui::ScrollArea::horizontal().id_salt("drip_colors").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_label(d.rainbow, "🌈").on_hover_text("Rainbow paint").clicked() {
                    d.rainbow = !d.rainbow;
                }
                if swatches(ui, &mut d.color) {
                    d.rainbow = false;
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = 110.0;
            ui.add(egui::Slider::new(&mut d.size, 2.0..=120.0).logarithmic(true).show_value(false).text("Size"));
            if ui.button("💥 Splash").clicked() {
                splash = true;
            }
            if status != MotionStatus::On {
                // No sensor: tilt with buttons.
                for (label, g) in [("↙", (-0.7, 0.7)), ("⬇", (0.0, 1.0)), ("↘", (0.7, 0.7)), ("⏸", (0.0, 0.0))] {
                    if ui.selectable_label(d.manual == g, label).on_hover_text("Which way the paint runs").clicked() {
                        d.manual = g;
                    }
                }
            }
            if ui.button("✔ Done").clicked() {
                done = true;
            }
        });
        if splash {
            let (w, h) = (self.doc.width as f32, self.doc.height as f32);
            let mut rng = wild::Rng::new(d.seed as u64 * 7 + 3);
            d.seed = d.seed.wrapping_add(1);
            let layer = &mut self.doc.layers[d.layer].pixels;
            let mut dirty = None;
            for _ in 0..7 {
                let (x, y) = (rng.range(0.1, 0.9) * w, rng.range(0.05, 0.6) * h);
                let c = rainbow(rng.f() * 7.0);
                let r = d.size * rng.range(0.8, 2.0);
                if let Some(rect) = wild::blob(layer, x, y, r, c, 1.0) {
                    dirty = Some(crate::tools::union(dirty, rect));
                }
                for _ in 0..3 {
                    let (dx, dy) = (rng.range(-1.0, 1.0) * r * 0.8, rng.range(-0.3, 1.0) * r * 0.8);
                    d.drips.push(Drip::new(x + dx, y + dy, c, r * rng.range(0.25, 0.45), rng.next_u64() as u32));
                }
            }
            if let Some(r) = dirty {
                self.dirty = Some(crate::tools::union(self.dirty, r));
            }
            self.modified = true;
        }
        if done {
            self.wild.drip = None;
            self.wild.panel = Panel::Menu;
            self.status = "Your drip painting is on its own layer. Undo removes it.".into();
        }
    }

    /// Paint with the finger and let the paint run. Returns true (it takes over the canvas).
    pub(super) fn drip_canvas(&mut self, ui: &mut egui::Ui, resp: &egui::Response, origin: Pos2) {
        let zoom = self.zoom;
        let motion = platform::motion();
        let (t, dt) = ui.input(|i| (i.time as f32, i.stable_dt.min(0.05)));
        let gesture = self.gesture;
        let Some(d) = &mut self.wild.drip else { return };
        if d.layer >= self.doc.layers.len() {
            self.wild.drip = None;
            return;
        }
        let gravity = if motion.status == MotionStatus::On { motion.gravity } else { d.manual };
        let color = if d.rainbow { rainbow(t) } else { [d.color[0], d.color[1], d.color[2]] };
        let layer = &mut self.doc.layers[d.layer].pixels;
        let mut dirty = None;
        let mut add = |r: Option<crate::document::Rect>| {
            if let Some(r) = r {
                dirty = Some(crate::tools::union(dirty, r));
            }
        };
        // Finger painting: a blob under the finger and new drips as it moves.
        let pointer = resp.interact_pointer_pos().filter(|_| !gesture && (resp.dragged() || resp.clicked() || resp.drag_started()));
        match pointer {
            Some(p) => {
                let (x, y) = ((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
                let r = d.size / 2.0;
                match d.last {
                    None => {
                        add(wild::blob(layer, x, y, r, color, 1.0));
                        d.drips.push(Drip::new(x, y, color, r * 0.55, (t * 1000.0) as u32));
                    }
                    Some((lx, ly)) => {
                        let dist = ((x - lx).powi(2) + (y - ly).powi(2)).sqrt();
                        let n = (dist / (r * 0.3).max(0.5)).ceil().max(1.0) as usize;
                        for i in 1..=n {
                            let k = i as f32 / n as f32;
                            add(wild::blob(layer, lx + (x - lx) * k, ly + (y - ly) * k, r, color, 1.0));
                        }
                        d.travelled += dist;
                        if d.travelled > r * 2.5 {
                            d.travelled = 0.0;
                            d.drips.push(Drip::new(x, y, color, r * 0.45, (t * 1000.0) as u32 + d.drips.len() as u32));
                        }
                    }
                }
                d.last = Some((x, y));
                self.modified = true;
            }
            None => d.last = None,
        }
        if d.drips.len() > 400 {
            let extra = d.drips.len() - 400;
            d.drips.drain(0..extra);
        }
        add(wild::step_drips(&mut d.drips, layer, gravity, dt, t));
        if let Some(r) = dirty {
            self.dirty = Some(crate::tools::union(self.dirty, r));
        }
        if !d.drips.is_empty() || pointer.is_some() {
            ui.ctx().request_repaint();
        }
        // An arrow showing which way the paint runs.
        let g = (gravity.0.powi(2) + gravity.1.powi(2)).sqrt();
        if g > 0.12 {
            let c = resp.rect.right_top() + vec2(-34.0, 34.0);
            let dir = vec2(gravity.0, gravity.1) / g * 20.0;
            ui.painter().circle_filled(c, 24.0, Color32::from_black_alpha(140));
            ui.painter().arrow(c - dir * 0.6, dir * 1.2, egui::Stroke::new(3.0, Color32::from_rgb(255, 120, 160)));
        }
    }

    // ------------------------------------------------------------ 3D pop

    fn start_pop(&mut self, ctx: &Context) {
        let base = small(&self.canvas, 1400);
        let (w, h) = base.dimensions();
        let subject = match &self.doc.selection {
            Some(s) => image::imageops::resize(s, w, h, image::imageops::FilterType::Triangle),
            None => fun::detect_subject(&base),
        };
        let l = wild::pop_layers(&base, &subject);
        self.wild.pop = Some(PopMode {
            back: texture(ctx, "pop-back", &l.back),
            front: texture(ctx, "pop-front", &l.front),
            shadow: texture(ctx, "pop-shadow", &l.shadow),
            aspect: w as f32 / h.max(1) as f32,
            depth: 1.0,
            tilt: (0.0, 0.0),
            rest: None,
            finger: None,
        });
        self.status = if self.doc.selection.is_some() {
            "Your selection pops out. Tilt your phone (or drag) to look around it!".into()
        } else {
            "Tilt your phone (or drag) to look around. Tip: select the subject first for a cleaner cut-out.".into()
        };
    }

    fn pop_ui(&mut self, ui: &mut egui::Ui) {
        let mut gif = false;
        let mut done = false;
        let Some(p) = &mut self.wild.pop else {
            ui.label("Tap 🕶 3D pop in the Wild menu to start.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = 120.0;
            ui.add(egui::Slider::new(&mut p.depth, 0.3..=2.5).show_value(false).text("Depth"));
            if ui.button("🎯 Re-centre").on_hover_text("Treat the way you're holding the phone now as straight").clicked() {
                p.rest = None;
            }
            if ui.button("📤 Save wobble GIF").clicked() {
                gif = true;
            }
            if ui.button("✔ Done").clicked() {
                done = true;
            }
        });
        if gif {
            let depth = p.depth;
            let base = small(&self.canvas, 480);
            let (w, h) = base.dimensions();
            let subject = match &self.doc.selection {
                Some(s) => image::imageops::resize(s, w, h, image::imageops::FilterType::Triangle),
                None => fun::detect_subject(&base),
            };
            let l: PopLayers = wild::pop_layers(&base, &subject);
            let frames: Vec<RgbaImage> = (0..24)
                .map(|i| {
                    let a = i as f32 / 24.0 * std::f32::consts::TAU;
                    wild::pop_frame(&l, a.cos(), a.sin() * 0.6, depth)
                })
                .collect();
            match magic::encode_gif(&frames, 60) {
                Ok(bytes) => self.save_wild(&format!("{}-3d.gif", self.name), &bytes),
                Err(e) => self.status = format!("Couldn't make the GIF: {e}"),
            }
        }
        if done {
            self.wild.pop = None;
            self.wild.panel = Panel::Menu;
        }
    }

    /// Draw the 3D pop view instead of the normal canvas.
    pub(super) fn pop_canvas(&mut self, ui: &mut egui::Ui, resp: &egui::Response, rect: egui::Rect) {
        let motion = platform::motion();
        let t = ui.input(|i| i.time) as f32;
        let Some(p) = &mut self.wild.pop else { return };
        // Fit the picture with room around it for the subject to pop out.
        let avail = rect.shrink(rect.width().min(rect.height()) * 0.08);
        let size = if avail.width() / avail.height() > p.aspect {
            vec2(avail.height() * p.aspect, avail.height())
        } else {
            vec2(avail.width(), avail.width() / p.aspect)
        };
        let frame = egui::Rect::from_center_size(rect.center(), size);
        // Where to look from: finger, then sensors, then a gentle automatic sway.
        if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.drag_started()) {
            let v = (pos - frame.center()) / (size * 0.5);
            p.finger = Some((v.x.clamp(-1.0, 1.0), v.y.clamp(-1.0, 1.0)));
        } else if resp.drag_stopped() {
            p.finger = None;
        }
        let target = if let Some(f) = p.finger {
            f
        } else if motion.status == MotionStatus::On {
            let rest = *p.rest.get_or_insert(motion.gravity);
            (((motion.gravity.0 - rest.0) * 3.0).clamp(-1.0, 1.0), ((motion.gravity.1 - rest.1) * 3.0).clamp(-1.0, 1.0))
        } else {
            ((t * 0.9).sin() * 0.8, (t * 0.6).cos() * 0.4)
        };
        p.tilt.0 += (target.0 - p.tilt.0) * 0.25;
        p.tilt.1 += (target.1 - p.tilt.1) * 0.25;
        let d = size.min_elem() * 0.05 * p.depth;
        let (tx, ty) = p.tilt;
        let painter = ui.painter_at(rect);
        let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let at = |zoom: f32, dx: f32, dy: f32| egui::Rect::from_center_size(frame.center() + vec2(dx, dy), size * zoom);
        // Back layer: moves the other way, clipped to the frame.
        let clipped = painter.with_clip_rect(frame);
        clipped.image(p.back.id(), at(1.12, -tx * d, -ty * d), uv, Color32::WHITE);
        // Front layer: free to leave the frame (that's the 3D trick), with a shadow.
        painter.image(p.shadow.id(), at(1.05, tx * d * 0.5 + d * 0.2, ty * d * 0.5 + d * 0.35), uv, Color32::WHITE);
        painter.image(p.front.id(), at(1.05, tx * d * 1.1, ty * d * 1.1), uv, Color32::WHITE);
        painter.rect_stroke(frame, 2.0, egui::Stroke::new(3.0, Color32::from_gray(235)), egui::StrokeKind::Outside);
        ui.ctx().request_repaint();
    }

    // ------------------------------------------------------------ canvas overlay

    /// Things drawn over the photo: the music playhead.
    pub(super) fn wild_overlay(&self, painter: &egui::Painter, img_rect: egui::Rect) {
        if let (Some(m), Some(t)) = (&self.wild.music, platform::sound_time()) {
            let k = (t / (m.tune.melody.len() as f32 * m.tune.step_secs)).clamp(0.0, 1.0);
            if k < 1.0 {
                let x = img_rect.left() + img_rect.width() * k;
                let col = Color32::from_rgba_unmultiplied(255, 230, 120, 220);
                painter.rect_filled(egui::Rect::from_min_max(pos2(x - 6.0, img_rect.top()), pos2(x + 6.0, img_rect.bottom())), 0.0, Color32::from_rgba_unmultiplied(255, 230, 120, 50));
                painter.line_segment([pos2(x, img_rect.top()), pos2(x, img_rect.bottom())], egui::Stroke::new(3.0, col));
                // The note being played, as a bouncing dot.
                let step = ((t / m.tune.step_secs) as usize).min(m.tune.melody.len() - 1);
                if let Some(n) = m.tune.melody[step] {
                    let y = img_rect.bottom() - (n as f32 - 52.0) / 40.0 * img_rect.height();
                    painter.circle_filled(pos2(x, y.clamp(img_rect.top() + 8.0, img_rect.bottom() - 8.0)), 9.0, col);
                }
            }
        }
    }

    // ------------------------------------------------------------ windows

    pub(super) fn wild_windows(&mut self, ctx: &Context) {
        self.voice_window(ctx);
        self.music_window(ctx);
        self.mosaic_window(ctx);
        self.ghost_window(ctx);
    }

    /// The 🎤 button was pressed. On the web the page starts (or stops) listening
    /// itself, inside the tap; elsewhere do it here.
    fn listen(&mut self) {
        if platform::speech_tap_handled() {
            return;
        }
        if platform::speech_poll_listening() {
            platform::speech_stop();
            return;
        }
        let ok = platform::speech_start();
        if let Some(v) = &mut self.wild.voice {
            v.note = if ok { "Listening… say what you want.".into() } else { "Voice isn't available here. Type instead, or use the 🎤 on your keyboard.".into() };
        }
    }

    /// Carry out a spoken or typed request.
    fn do_voice(&mut self, ctx: &Context, text: &str) {
        let steps = wild::parse_voice(text);
        if let Some(v) = &mut self.wild.voice {
            v.heard.insert(0, text.trim().to_string());
            v.heard.truncate(4);
            v.text.clear();
        }
        if steps.is_empty() {
            self.status = format!("Sorry, I didn't understand “{}”. Try “make it moodier” or “add sunset colours”.", text.trim());
            if let Some(v) = &mut self.wild.voice {
                v.note = "Hmm, I didn't get that. Try one of the examples.".into();
            }
            return;
        }
        let edits: Vec<_> = steps.iter().filter_map(|s| if let Voice::Edit(e, k) = s { Some((*e, *k)) } else { None }).collect();
        for s in &steps {
            match s {
                Voice::Undo => self.run(ctx, Action::Undo),
                Voice::Redo => self.run(ctx, Action::Redo),
                Voice::Reset => {
                    self.cancel_dialog();
                    self.history.jump_to(0, &mut self.doc);
                    self.full_refresh = true;
                    self.status = "Back to the original.".into();
                }
                Voice::Edit(..) => {}
            }
        }
        if !edits.is_empty() {
            self.cancel_dialog();
            let names: Vec<&str> = edits.iter().map(|(e, _)| e.name()).collect();
            let label = format!("Voice: {}", names.join(", "));
            self.edit(&label, |d| d.apply_to_active(|img| edits.iter().fold(img.clone(), |acc, (e, k)| e.apply(&acc, *k))));
            self.status = format!("🗣 Done: {}", names.join(", "));
            if let Some(v) = &mut self.wild.voice {
                v.note = format!("✔ {}", names.join(", "));
            }
        }
    }

    fn voice_window(&mut self, ctx: &Context) {
        let Some(v) = &mut self.wild.voice else { return };
        let mut open = true;
        let (mut go, mut mic) = (None, false);
        let supported = platform::speech_supported();
        let listening = supported && platform::speech_poll_listening();
        let mut mic_rect = None;
        window(ctx, "🗣 Talk to edit", &mut open, true).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if supported {
                    let r = ui.button(egui::RichText::new(if listening { "⏹ Stop" } else { "🎤 Speak" }).size(18.0));
                    mic_rect = Some((r.rect.left(), r.rect.top(), r.rect.width(), r.rect.height()));
                    if r.clicked() {
                        mic = true;
                    }
                }
                let r = ui.add(egui::TextEdit::singleline(&mut v.text).hint_text("…or type: make it moodier").desired_width(ui.available_width() - 50.0));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !v.text.trim().is_empty() {
                    go = Some(v.text.clone());
                }
                if ui.button("Go").clicked() && !v.text.trim().is_empty() {
                    go = Some(v.text.clone());
                }
            });
            if !v.note.is_empty() {
                ui.label(egui::RichText::new(&v.note).strong());
            }
            ui.label(egui::RichText::new("Try saying:").weak());
            ui.horizontal_wrapped(|ui| {
                for ex in ["make it moodier", "add sunset colors", "brighter and warmer", "make it a cartoon", "night time", "undo"] {
                    if ui.small_button(ex).clicked() {
                        go = Some(ex.to_string());
                    }
                }
            });
            if !v.heard.is_empty() {
                ui.label(egui::RichText::new(format!("Heard: {}", v.heard.join(" · "))).weak().small());
            }
            if !supported {
                ui.label(egui::RichText::new("Tip: tap the box, then the 🎤 on your keyboard to talk.").weak().small());
            }
        });
        platform::speech_button(if open { mic_rect } else { None }, ctx.pixels_per_point());
        if mic {
            self.listen();
        }
        if let Some(text) = go {
            self.do_voice(ctx, &text);
        }
        if !open {
            platform::speech_stop();
            self.wild.voice = None;
        }
    }

    fn music_window(&mut self, ctx: &Context) {
        let Some(m) = &self.wild.music else { return };
        let mut open = true;
        let (mut play, mut stop, mut save, mut remake, mut close) = (false, false, false, false, false);
        let playing = platform::sound_time().is_some();
        let mood = m.tune.mood.clone();
        let notes: Vec<Option<u8>> = m.tune.melody.clone();
        window(ctx, "🎵 Photo to music", &mut open, false).show(ctx, |ui| {
            ui.label(egui::RichText::new(format!("Your photo sounds: {mood}")).strong());
            ui.label(egui::RichText::new("Colours pick the notes (left to right), brightness picks how high and loud, and dark photos play in a minor key.").weak());
            // A little piano-roll picture of the tune.
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(320.0), 46.0), Sense::hover());
            ui.painter().rect_filled(r, 6.0, Color32::from_gray(30));
            let n = notes.len().max(1) as f32;
            for (i, note) in notes.iter().enumerate() {
                if let Some(note) = note {
                    let x = r.left() + (i as f32 + 0.5) / n * r.width();
                    let y = r.bottom() - 4.0 - (*note as f32 - 52.0) / 40.0 * (r.height() - 8.0);
                    let hue = (*note as f32 % 12.0) / 12.0;
                    let c = egui::ecolor::Hsva::new(hue, 0.7, 1.0, 1.0);
                    ui.painter().circle_filled(pos2(x, y.clamp(r.top() + 3.0, r.bottom() - 3.0)), 3.5, Color32::from(c));
                }
            }
            ui.horizontal(|ui| {
                if platform::CAN_PLAY_SOUND {
                    if playing {
                        if ui.button(egui::RichText::new("⏹ Stop").size(16.0)).clicked() {
                            stop = true;
                        }
                    } else if ui.button(egui::RichText::new("▶ Play").size(16.0)).clicked() {
                        play = true;
                    }
                }
                if ui.button("📤 Save song").clicked() {
                    save = true;
                }
                if ui.button("🔄 From this photo").on_hover_text("Make the tune again from the photo as it is now").clicked() {
                    remake = true;
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
            if platform::CAN_PLAY_SOUND {
                ui.label(egui::RichText::new("No sound? Turn the volume up and check the silent switch.").weak().small());
            }
        });
        if remake {
            let tune = wild::compose(&small(&self.canvas, 800));
            let wav = wild::render_wav(&tune);
            self.wild.music = Some(MusicDialog { tune, wav });
            play = platform::CAN_PLAY_SOUND;
        }
        if play && let Some(m) = &self.wild.music {
            platform::sound_play(&m.wav);
        }
        if stop {
            platform::sound_stop();
        }
        if save && let Some(m) = &self.wild.music {
            let wav = m.wav.clone();
            self.save_wild(&format!("{}-song.wav", self.name), &wav);
        }
        if !open || close {
            platform::sound_stop();
            self.wild.music = None;
        }
    }

    /// A photo (or several) picked for the mosaic or ghost arrived.
    pub(super) fn receive_wild(&mut self, ctx: &Context, target: Target, name: &str, bytes: &[u8]) {
        let img = match crate::io::decode(bytes) {
            Ok(i) => i,
            Err(e) => {
                self.status = format!("Could not open {name}: {e}");
                return;
            }
        };
        match target {
            Target::Mosaic => {
                let m = self.wild.mosaic.get_or_insert(MosaicDialog { tiles: Vec::new(), own: false, across: 40, tint: 0.5, preview: None, shown: None });
                if m.own {
                    m.tiles.clear();
                    m.own = false;
                }
                m.tiles.push(Tile::new(&small(&img, 300)));
                m.shown = None;
                self.status = format!("{} photos ready for the mosaic.", m.tiles.len());
                ctx.request_repaint();
            }
            Target::Ghost => {
                let (w, h) = (self.doc.width, self.doc.height);
                let fitted = small(&img, w.max(h).min(2048));
                let mask = fun::detect_subject(&fitted);
                let g = self.wild.ghost.get_or_insert(GhostDialog {
                    photo: None,
                    layer: None,
                    past_len: 0,
                    opacity: 0.55,
                    person_only: true,
                    glow: true,
                    shown: None,
                });
                g.photo = Some((fitted, mask));
                g.shown = None;
                self.status = "👻 Spooky! Adjust how see-through the ghost is, then tap Keep.".into();
            }
            _ => {}
        }
    }

    fn mosaic_window(&mut self, ctx: &Context) {
        let Some(m) = &mut self.wild.mosaic else { return };
        let mut open = true;
        let (mut more, mut own, mut apply, mut close) = (false, false, false, false);
        window(ctx, "🧩 Photo mosaic", &mut open, false).show(ctx, |ui| {
            if let Some(t) = &m.preview {
                let size = t.size_vec2();
                let k = (ui.available_width() / size.x).min(220.0 / size.y);
                ui.vertical_centered(|ui| ui.add(egui::Image::new(SizedTexture::new(t.id(), size * k)).corner_radius(6.0)));
            }
            ui.label(if m.tiles.is_empty() {
                "No tiles yet: add photos, or use copies of this photo.".to_string()
            } else if m.own {
                format!("Using {} copies of this photo.", m.tiles.len())
            } else {
                format!("Made from {} of your photos.", m.tiles.len())
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("➕ Add photos").clicked() {
                    more = true;
                }
                if ui.button("🔁 Use this photo").on_hover_text("Build it from coloured copies of this photo").clicked() {
                    own = true;
                }
            });
            ui.add(egui::Slider::new(&mut m.across, 10..=90).text("Tiles across"));
            ui.add(egui::Slider::new(&mut m.tint, 0.0..=1.0).show_value(false).text("Picture ↔ Photos"));
            ui.horizontal(|ui| {
                if ui.add_enabled(!m.tiles.is_empty(), egui::Button::new(egui::RichText::new("✔ Make mosaic").size(16.0))).clicked() {
                    apply = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        // Refresh the preview when something changed (not while a slider is held).
        let want = (m.tiles.len(), m.across, (m.tint * 100.0) as u32, self.fun.version);
        let busy = ctx.input(|i| i.pointer.any_down());
        if !m.tiles.is_empty() && m.shown != Some(want) && !busy {
            let base = small(&self.canvas, 420);
            let prev = wild::mosaic(&base, &m.tiles, m.across, m.tint);
            m.preview = Some(texture(ctx, "mosaic-preview", &prev));
            m.shown = Some(want);
        }
        if more {
            platform::pick_image(&self.inbox, Target::Mosaic, ctx);
        }
        if own {
            m.tiles = wild::tiles_from_photo(&self.canvas, 36);
            m.own = true;
            m.shown = None;
        }
        if apply {
            let tiles = std::mem::take(&mut m.tiles);
            let (across, tint) = (m.across, m.tint);
            self.wild.mosaic = None;
            self.edit("Photo mosaic", |d| d.apply_to_active(|img| wild::mosaic(img, &tiles, across, tint)));
            self.status = "🧩 Mosaic made! Zoom in to see every little photo.".into();
        } else if !open || close {
            self.wild.mosaic = None;
        }
    }

    fn ghost_window(&mut self, ctx: &Context) {
        let Some(g) = &mut self.wild.ghost else { return };
        let mut open = true;
        let (mut pick, mut keep, mut cancel) = (false, false, false);
        window(ctx, "👻 Ghost mode", &mut open, false).show(ctx, |ui| {
            if g.photo.is_none() {
                ui.label("Pick a photo of the person who should appear as a ghost.");
            }
            ui.add(egui::Slider::new(&mut g.opacity, 0.1..=1.0).show_value(false).text("Ghostliness"));
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut g.person_only, "Just the person");
                ui.checkbox(&mut g.glow, "Spooky glow");
            });
            ui.label(egui::RichText::new("The ghost is its own layer: use the Move tool to put it anywhere.").weak().small());
            ui.horizontal(|ui| {
                if ui.button("🖼 Other photo").clicked() {
                    pick = true;
                }
                if ui.add_enabled(g.layer.is_some(), egui::Button::new(egui::RichText::new("✔ Keep").size(16.0))).clicked() {
                    keep = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        let want = ((g.opacity * 100.0) as u32, g.person_only, g.glow);
        let busy = ctx.input(|i| i.pointer.any_down());
        let fresh = if let Some((photo, mask)) = g.photo.as_ref().filter(|_| g.shown != Some(want) && !busy) {
            g.shown = Some(want);
            let layer = wild::ghost_layer(self.doc.width, self.doc.height, photo, g.person_only.then_some(mask), g.opacity, g.glow);
            let ours = g.layer.filter(|&i| i < self.doc.layers.len() && self.history.past.len() == g.past_len);
            Some((layer, ours))
        } else {
            None
        };
        // The ghost layer is added once, then updated in place.
        match fresh {
            Some((layer, Some(i))) => {
                self.doc.layers[i].pixels = layer;
                self.full_refresh = true;
            }
            Some((layer, None)) => {
                self.edit("Ghost", |d| d.add_image_layer("Ghost".into(), &layer));
                let (active, len) = (self.doc.active, self.history.past.len());
                if let Some(g) = &mut self.wild.ghost {
                    g.layer = Some(active);
                    g.past_len = len;
                }
            }
            None => {}
        }
        if pick {
            platform::pick_image(&self.inbox, Target::Ghost, ctx);
        }
        if keep {
            self.wild.ghost = None;
            self.status = "👻 Ghost added on its own layer.".into();
        } else if (cancel || !open)
            && let Some(g) = self.wild.ghost.take()
            && g.layer.is_some()
            && self.history.past.len() == g.past_len
        {
            self.history.discard_last(&mut self.doc);
            self.full_refresh = true;
        }
    }

    /// Hand a finished file to the user (Share sheet on iPhone, Save dialog on desktop).
    fn save_wild(&mut self, file: &str, bytes: &[u8]) {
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

/// Button text for the wild menu on phones.
fn short_label(a: &Action) -> &'static str {
    match a {
        Action::TiltPaint => "🎨 Ibsen effect",
        Action::Hollis => "🟣 Hollis effect",
        Action::Planks => "🪵 Renner effect",
        Action::Terrell => "🖌 Terrell effect",
        Action::Wray => "🌀 Wray effect",
        Action::ShakeRemix => "🎲 Shake remix",
        Action::TalkEdit => "🗣 Talk to edit",
        Action::PhotoMusic => "🎵 Photo music",
        Action::Glitch => "👾 Glitch",
        Action::Pop3d => "🕶 3D pop",
        Action::Mosaic => "🧩 Mosaic",
        Action::Ghost => "👻 Ghost",
        _ => "",
    }
}
