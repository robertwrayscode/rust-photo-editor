//! The editor window: menus, toolbox, canvas, panels and dialogs.

use eframe::egui::{
    self, Align2, Color32, ColorImage, Context, Key, KeyboardShortcut, Modifiers, Pos2, Sense, StrokeKind, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};
use image::{GrayImage, Rgba, RgbaImage};
use rayon::prelude::*;
use crate::{
    adjust::{self, Adjustment},
    blend::BlendMode,
    document::{Document, Rect},
    history::History,
    io,
    tools::{self, BrushSettings, Stroke, Tool},
};
use std::path::PathBuf;

use crate::platform::{self, PHONE_FILES as IS_WEB, Inbox, Target};

mod fun_ui;
mod magic_ui;
mod wild_ui;

const TILE: u32 = 1024;

// ------------------------------------------------------------------ textures

/// A big image split into GPU textures of at most `TILE` pixels per side,
/// so any image size works and brush strokes only re-upload what changed.
struct Tiled {
    tiles: Vec<(Rect, TextureHandle)>,
    size: (u32, u32),
}

fn tex_options() -> TextureOptions {
    TextureOptions::NEAREST.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

impl Tiled {
    fn new(ctx: &Context, name: &str, w: u32, h: u32, f: &(dyn Fn(u32, u32) -> Color32 + Sync)) -> Self {
        let mut rects = Vec::new();
        for ty in (0..h).step_by(TILE as usize) {
            for tx in (0..w).step_by(TILE as usize) {
                rects.push(Rect { x: tx, y: ty, w: TILE.min(w - tx), h: TILE.min(h - ty) });
            }
        }
        let images: Vec<ColorImage> = rects.par_iter().map(|r| make_image(*r, f)).collect();
        let tiles = rects
            .into_iter()
            .zip(images)
            .enumerate()
            .map(|(i, (r, img))| (r, ctx.load_texture(format!("{name}-{i}"), img, tex_options())))
            .collect();
        Self { tiles, size: (w, h) }
    }

    fn update(&mut self, r: Rect, f: &(dyn Fn(u32, u32) -> Color32 + Sync)) {
        for (t, tex) in &mut self.tiles {
            let x0 = r.x.max(t.x);
            let y0 = r.y.max(t.y);
            let x1 = (r.x + r.w).min(t.x + t.w);
            let y1 = (r.y + r.h).min(t.y + t.h);
            if x1 > x0 && y1 > y0 {
                let img = make_image(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }, f);
                tex.set_partial([(x0 - t.x) as usize, (y0 - t.y) as usize], img, tex_options());
            }
        }
    }

    fn paint(&self, painter: &egui::Painter, origin: Pos2, zoom: f32, tint: Color32) {
        let uv = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (t, tex) in &self.tiles {
            let min = origin + vec2(t.x as f32, t.y as f32) * zoom;
            let rect = egui::Rect::from_min_size(min, vec2(t.w as f32, t.h as f32) * zoom);
            if painter.clip_rect().intersects(rect) {
                painter.image(tex.id(), rect, uv, tint);
            }
        }
    }
}

fn make_image(r: Rect, f: &(dyn Fn(u32, u32) -> Color32 + Sync)) -> ColorImage {
    let mut px = Vec::with_capacity((r.w * r.h) as usize);
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            px.push(f(x, y));
        }
    }
    ColorImage::new([r.w as usize, r.h as usize], px)
}

/// Pixel shown on screen: the image over a grey/white checkerboard.
fn over_checker(img: &RgbaImage, x: u32, y: u32) -> Color32 {
    let p = img.get_pixel(x, y);
    let bg = if ((x >> 3) + (y >> 3)) & 1 == 0 { 204.0 } else { 255.0 };
    let a = p[3] as f32 / 255.0;
    let c = |v: u8| (v as f32 * a + bg * (1.0 - a)).round() as u8;
    Color32::from_rgb(c(p[0]), c(p[1]), c(p[2]))
}

/// Selection overlay: darken unselected pixels and draw a dashed edge.
fn selection_px(m: &GrayImage, x: u32, y: u32) -> Color32 {
    let (w, h) = m.dimensions();
    let v = m.get_pixel(x, y)[0];
    let sel = |x: u32, y: u32| m.get_pixel(x, y)[0] >= 128;
    if v >= 128 {
        let edge = x == 0 || y == 0 || x + 1 == w || y + 1 == h || !sel(x - 1, y) || !sel(x + 1, y) || !sel(x, y - 1) || !sel(x, y + 1);
        if edge {
            return if ((x + y) / 4).is_multiple_of(2) { Color32::BLACK } else { Color32::WHITE };
        }
        Color32::TRANSPARENT
    } else {
        Color32::from_black_alpha(((255 - v) as f32 * 0.35) as u8)
    }
}

// ------------------------------------------------------------------ actions

#[derive(Clone, Debug, PartialEq)]
enum Action {
    New,
    Open,
    OpenAsLayer,
    Save,
    SaveAs,
    Export,
    Quit,
    Undo,
    Redo,
    SelectAll,
    Deselect,
    InvertSelection,
    DeleteSelected,
    CropToSelection,
    ResizeImage,
    Rotate90,
    Rotate270,
    Rotate180,
    FlipH,
    FlipV,
    AddLayer,
    DuplicateLayer,
    DeleteLayer,
    MergeDown,
    Flatten,
    LayerUp,
    LayerDown,
    Adjust(Adjustment),
    Invert,
    Grayscale,
    Sepia,
    AutoLevels,
    AutoEnhance,
    EdgeDetect,
    Emboss,
    ZoomIn,
    ZoomOut,
    Fit,
    ActualSize,
    ToggleCompare,
    CommandPalette,
    SwapColors,
    ResetColors,
    SelectTool(Tool),
    // Fun, phone-friendly features (see fun_ui.rs)
    Camera,
    Share,
    Looks,
    Stickers,
    AddText,
    Doodle,
    Collage,
    Sky,
    PortraitBlur,
    // Magic features (see magic_ui.rs)
    Magic,
    Timeline,
    TimeMachine,
    ColorMatch,
    SmartCrop,
    Recipe,
    SecretMessage,
    LivingPhoto,
    // Wild features (see wild_ui.rs)
    Wild,
    TiltPaint,
    ShakeRemix,
    TalkEdit,
    PhotoMusic,
    Glitch,
    Pop3d,
    Mosaic,
    Ghost,
    Hollis,
    Planks,
    Terrell,
    Wray,
}

fn adjustment_presets() -> Vec<Adjustment> {
    vec![
        Adjustment::BrightnessContrast { brightness: 0.0, contrast: 0.0 },
        Adjustment::Levels { in_black: 0.0, in_white: 255.0, gamma: 1.0, out_black: 0.0, out_white: 255.0 },
        Adjustment::Exposure { stops: 0.0 },
        Adjustment::HueSaturation { hue: 0.0, saturation: 0.0, lightness: 0.0 },
        Adjustment::Vibrance { amount: 0.0 },
        Adjustment::TemperatureTint { temperature: 0.0, tint: 0.0 },
        Adjustment::Threshold { level: 128.0 },
        Adjustment::Posterize { levels: 6 },
    ]
}

fn filter_presets() -> Vec<Adjustment> {
    vec![
        Adjustment::GaussianBlur { sigma: 2.0 },
        Adjustment::UnsharpMask { sigma: 1.5, amount: 1.0, threshold: 2 },
        Adjustment::Noise { amount: 10.0 },
        Adjustment::Pixelate { size: 8 },
        Adjustment::Vignette { amount: 40.0 },
    ]
}

impl Action {
    fn label(&self) -> String {
        match self {
            Action::New => "New…".into(),
            Action::Open => "Open…".into(),
            Action::OpenAsLayer => "Open as Layer…".into(),
            Action::Save => "Save".into(),
            Action::SaveAs => "Save As…".into(),
            Action::Export => "Export…".into(),
            Action::Quit => "Quit".into(),
            Action::Undo => "Undo".into(),
            Action::Redo => "Redo".into(),
            Action::SelectAll => "Select All".into(),
            Action::Deselect => "Deselect".into(),
            Action::InvertSelection => "Invert Selection".into(),
            Action::DeleteSelected => "Clear Selected Pixels".into(),
            Action::CropToSelection => "Crop to Selection".into(),
            Action::ResizeImage => "Image Size…".into(),
            Action::Rotate90 => "Rotate 90° Clockwise".into(),
            Action::Rotate270 => "Rotate 90° Counter-clockwise".into(),
            Action::Rotate180 => "Rotate 180°".into(),
            Action::FlipH => "Flip Horizontal".into(),
            Action::FlipV => "Flip Vertical".into(),
            Action::AddLayer => "New Layer".into(),
            Action::DuplicateLayer => "Duplicate Layer".into(),
            Action::DeleteLayer => "Delete Layer".into(),
            Action::MergeDown => "Merge Down".into(),
            Action::Flatten => "Flatten Image".into(),
            Action::LayerUp => "Move Layer Up".into(),
            Action::LayerDown => "Move Layer Down".into(),
            Action::Adjust(a) => format!("{}…", a.name()),
            Action::Invert => "Invert".into(),
            Action::Grayscale => "Black & White".into(),
            Action::Sepia => "Sepia".into(),
            Action::AutoLevels => "Auto Levels".into(),
            Action::AutoEnhance => "✨ Auto Enhance".into(),
            Action::EdgeDetect => "Find Edges".into(),
            Action::Emboss => "Emboss".into(),
            Action::ZoomIn => "Zoom In".into(),
            Action::ZoomOut => "Zoom Out".into(),
            Action::Fit => "Fit on Screen".into(),
            Action::ActualSize => "Actual Pixels (100%)".into(),
            Action::ToggleCompare => "Before/After Split View".into(),
            Action::CommandPalette => "Command Palette".into(),
            Action::SwapColors => "Swap Colors".into(),
            Action::ResetColors => "Reset Colors".into(),
            Action::SelectTool(t) => format!("Tool: {}", t.info().1),
            Action::Camera => "📷 Take a Photo".into(),
            Action::Share => "📤 Share Photo".into(),
            Action::Looks => "🎨 Filter Looks".into(),
            Action::Stickers => "😀 Stickers".into(),
            Action::AddText => "🔤 Add Text…".into(),
            Action::Doodle => "✍ Draw (Doodle Layer)".into(),
            Action::Collage => "🖼 Collage Maker…".into(),
            Action::Sky => "🌅 Replace Sky…".into(),
            Action::PortraitBlur => "👤 Blur Background…".into(),
            Action::Magic => "✨ Magic Tools".into(),
            Action::Timeline => "⏪ Edit Timeline".into(),
            Action::TimeMachine => "⏳ Time Machine (Past Decades)".into(),
            Action::ColorMatch => "🌈 Color Match…".into(),
            Action::SmartCrop => "✂ Smart Crop Suggestions".into(),
            Action::Recipe => "📋 Recipe Code…".into(),
            Action::SecretMessage => "🔒 Secret Message…".into(),
            Action::LivingPhoto => "🎞 Living Photo…".into(),
            Action::Wild => "🤪 Wild Tools".into(),
            Action::TiltPaint => "🎨 Ibsen Effect (Tilt-to-Paint Drips)".into(),
            Action::Hollis => "🟣 Hollis Effect (Geometric Painting)".into(),
            Action::Planks => "🪵 Renner Effect (Wooden Planks)".into(),
            Action::Terrell => "🖌 Terrell Effect (Loose Painting)".into(),
            Action::Wray => "🌀 Wray Effect (Thick Knife Painting)".into(),
            Action::ShakeRemix => "🎲 Shake to Remix".into(),
            Action::TalkEdit => "🗣 Talk to Edit…".into(),
            Action::PhotoMusic => "🎵 Photo to Music…".into(),
            Action::Glitch => "👾 Glitch Art".into(),
            Action::Pop3d => "🕶 3D Pop".into(),
            Action::Mosaic => "🧩 Photo Mosaic…".into(),
            Action::Ghost => "👻 Ghost Mode…".into(),
        }
    }

    fn shortcut(&self) -> Option<KeyboardShortcut> {
        let cmd = Modifiers::COMMAND;
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        let k = |m, key| Some(KeyboardShortcut::new(m, key));
        match self {
            Action::New => k(cmd, Key::N),
            Action::Open => k(cmd, Key::O),
            Action::Save => k(cmd, Key::S),
            Action::SaveAs => k(cs, Key::S),
            Action::Export => k(cs, Key::E),
            Action::Quit => k(cmd, Key::Q),
            Action::Undo => k(cmd, Key::Z),
            Action::Redo => k(cs, Key::Z),
            Action::SelectAll => k(cmd, Key::A),
            Action::Deselect => k(cmd, Key::D),
            Action::InvertSelection => k(cs, Key::I),
            Action::DeleteSelected => k(Modifiers::NONE, Key::Delete),
            Action::ResizeImage => k(Modifiers::COMMAND | Modifiers::ALT, Key::I),
            Action::AddLayer => k(cs, Key::N),
            Action::DuplicateLayer => k(cmd, Key::J),
            Action::MergeDown => k(cmd, Key::E),
            Action::Invert => k(cmd, Key::I),
            Action::AutoEnhance => k(cs, Key::A),
            Action::ZoomIn => k(cmd, Key::Equals),
            Action::ZoomOut => k(cmd, Key::Minus),
            Action::Fit => k(cmd, Key::Num0),
            Action::ActualSize => k(cmd, Key::Num1),
            Action::CommandPalette => k(cmd, Key::K),
            Action::Adjust(Adjustment::Levels { .. }) => k(cmd, Key::L),
            Action::Adjust(Adjustment::HueSaturation { .. }) => k(cmd, Key::U),
            Action::Adjust(Adjustment::BrightnessContrast { .. }) => k(cmd, Key::B),
            _ => None,
        }
    }

    /// Everything the command palette can run.
    fn all() -> Vec<Action> {
        use Action::*;
        let mut v = vec![
            New, Open, OpenAsLayer, Save, SaveAs, Export, Undo, Redo, SelectAll, Deselect, InvertSelection,
            DeleteSelected, CropToSelection, ResizeImage, Rotate90, Rotate270, Rotate180, FlipH, FlipV, AddLayer,
            DuplicateLayer, DeleteLayer, MergeDown, Flatten, LayerUp, LayerDown, Invert, Grayscale, Sepia, AutoLevels,
            AutoEnhance, EdgeDetect, Emboss, ZoomIn, ZoomOut, Fit, ActualSize, ToggleCompare, SwapColors, ResetColors, Quit,
        ];
        v.extend(adjustment_presets().into_iter().map(Adjust));
        v.extend(filter_presets().into_iter().map(Adjust));
        v.extend(Tool::ALL.into_iter().map(SelectTool));
        v.extend(PhotoApp::fun_menu_items());
        v.extend(PhotoApp::magic_menu_items());
        v.extend(PhotoApp::wild_menu_items());
        v
    }
}

// ------------------------------------------------------------------ app state

struct AdjustDialog {
    adj: Adjustment,
    original: RgbaImage,
    preview: bool,
    applied: Option<Adjustment>,
}

enum Modal {
    New { w: u32, h: u32, transparent: bool },
    Resize { w: u32, h: u32, keep: bool },
    ConfirmQuit,
    Export,
}

/// What a click-and-drag on the canvas is doing.
enum Drag {
    None,
    Paint(Stroke),
    Pan,
    Rubber { start: (f32, f32), now: (f32, f32) },
    Move { start: (f32, f32), original: RgbaImage, offset: (i64, i64) },
}

pub struct PhotoApp {
    doc: Document,
    history: History,
    path: Option<PathBuf>,
    modified: bool,

    tool: Tool,
    brush: BrushSettings,
    fg: [u8; 4],
    bg: [u8; 4],
    tolerance: u32,
    contiguous: bool,
    shape_outline: bool,
    outline_width: f32,
    jpeg_quality: u8,
    clone_source: Option<(f32, f32)>,
    clone_offset: Option<(f32, f32)>,

    zoom: f32,
    pan: Vec2,
    fit_pending: bool,
    drag: Drag,
    pending_crop: Option<Rect>,

    canvas: RgbaImage,
    display: Option<Tiled>,
    selection_tex: Option<Tiled>,
    full_refresh: bool,
    dirty: Option<Rect>,

    original: Option<(RgbaImage, Tiled)>,
    compare: bool,
    split: f32,

    histogram: [[u32; 256]; 4],
    dialog: Option<AdjustDialog>,
    modal: Option<Modal>,
    palette: Option<(String, usize)>,
    status: String,
    cursor: Option<(u32, u32)>,
    allow_close: bool,

    /// Files picked asynchronously (always used on the web).
    inbox: Inbox,
    /// Document name without extension, used for downloads on the web.
    name: String,
    /// Phone-sized window: tools at the bottom, panels on demand.
    compact: bool,
    style_compact: Option<bool>,
    show_panels: bool,
    /// Touch replacement for holding Alt (clone source, eyedropper background).
    alt_mode: bool,
    /// A two-finger gesture is in progress.
    gesture: bool,
    last_view: Option<Vec2>,
    last_title: String,
    /// State of the fun features (looks, stickers, collage…).
    fun: fun_ui::Fun,
    /// State of the magic features (timeline, time machine, secret messages…).
    magic: magic_ui::Magic,
    /// State of the wild features (tilt paint, remix, voice, music…).
    wild: wild_ui::Wild,
}

impl PhotoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        platform::init(&cc.egui_ctx);
        let mut app = Self {
            doc: Document::new(1280, 800, Rgba([255, 255, 255, 255])),
            history: History::new("New document"),
            path: None,
            modified: false,
            tool: Tool::Brush,
            brush: BrushSettings::default(),
            fg: [0, 0, 0, 255],
            bg: [255, 255, 255, 255],
            tolerance: 32,
            contiguous: true,
            shape_outline: false,
            outline_width: 4.0,
            jpeg_quality: 90,
            clone_source: None,
            clone_offset: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_pending: true,
            drag: Drag::None,
            pending_crop: None,
            canvas: RgbaImage::new(1, 1),
            display: None,
            selection_tex: None,
            full_refresh: true,
            dirty: None,
            original: None,
            compare: false,
            split: 0.5,
            histogram: [[0; 256]; 4],
            dialog: None,
            modal: None,
            palette: None,
            status: if IS_WEB {
                "Welcome! Tap 📂 or 📷 to start. Pinch to zoom, two-finger tap to undo.".into()
            } else {
                "Welcome! Open an image with Ctrl+O, or drop one onto the window. Ctrl+K finds any command.".into()
            },
            cursor: None,
            allow_close: false,
            inbox: Inbox::default(),
            name: "Untitled".into(),
            compact: false,
            style_compact: None,
            show_panels: false,
            alt_mode: false,
            gesture: false,
            last_view: None,
            last_title: String::new(),
            fun: fun_ui::Fun::default(),
            magic: magic_ui::Magic::default(),
            wild: wild_ui::Wild::default(),
        };
        if let Some(p) = open {
            app.open_path(&cc.egui_ctx, p);
        }
        app
    }

    fn fg(&self) -> Rgba<u8> {
        Rgba(self.fg)
    }

    fn set_doc(&mut self, ctx: &Context, doc: Document, label: &str) {
        self.doc = doc;
        self.history = History::new(label);
        self.modified = false;
        self.fit_pending = true;
        self.full_refresh = true;
        self.pending_crop = None;
        self.drag = Drag::None;
        self.dialog = None;
        self.clone_source = None;
        self.fun_reset();
        self.magic_reset();
        self.wild_reset();
        let orig = self.doc.composite();
        let tiled = Tiled::new(ctx, "original", orig.width(), orig.height(), &|x, y| over_checker(&orig, x, y));
        self.original = Some((orig, tiled));
    }

    fn open_path(&mut self, ctx: &Context, p: PathBuf) {
        match io::open(&p) {
            Ok(doc) => {
                let label = format!("Open {}", file_name(&p));
                self.set_doc(ctx, doc, &label);
                self.status = format!("Opened {} ({} × {})", p.display(), self.doc.width, self.doc.height);
                self.name = stem(&file_name(&p));
                self.path = Some(p);
            }
            Err(e) => self.status = format!("Could not open {}: {e}", p.display()),
        }
    }

    /// Handle a file that arrived as bytes (web picker, web drag-and-drop).
    fn open_picked(&mut self, ctx: &Context, picked: platform::Picked) {
        let platform::Picked { name, bytes, target } = picked;
        if target == Target::Collage {
            self.receive_collage(ctx, &name, &bytes);
            return;
        }
        if matches!(target, Target::Mosaic | Target::Ghost) {
            self.receive_wild(ctx, target, &name, &bytes);
            return;
        }
        if target == Target::Reference {
            self.receive_reference(ctx, &name, &bytes);
            return;
        }
        if target == Target::Layer {
            match io::decode(&bytes) {
                Ok(img) => {
                    let img = limit_size(img, &mut self.status);
                    self.edit("Place image", |d| d.add_image_layer(name.clone(), &img));
                }
                Err(e) => self.status = format!("Could not open {name}: {e}"),
            }
            return;
        }
        match io::open_bytes(&name, &bytes) {
            Ok(mut doc) => {
                let mut note = String::new();
                if doc.layers.len() == 1 {
                    let img = std::mem::take(&mut doc.layers[0].pixels);
                    doc = Document::from_image(limit_size(img, &mut note));
                }
                self.set_doc(ctx, doc, &format!("Open {name}"));
                self.status = format!("Opened {name} ({} × {}) {note}", self.doc.width, self.doc.height);
                self.name = stem(&name);
                self.path = None;
            }
            Err(e) => self.status = format!("Could not open {name}: {e}"),
        }
    }

    /// Web: encode and hand the file to the browser (Share sheet on iPhone).
    fn deliver(&mut self, ext: &str) {
        let file = if ext == "rpe" { format!("{}.rpe", self.name) } else { format!("{}-edited.{ext}", self.name) };
        match io::encode(&self.doc, &file, self.jpeg_quality) {
            #[cfg(any(target_arch = "wasm32", target_os = "ios"))]
            Ok(bytes) => match platform::deliver(&file, &bytes) {
                Ok(()) => {
                    self.status = format!("Saved {file}");
                    if ext == "rpe" {
                        self.modified = false;
                    }
                }
                Err(e) => self.status = format!("Save failed: {e}"),
            },
            #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
            Ok(_) => {}
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    /// Record an undo step, then mark the document changed.
    fn checkpoint(&mut self, label: &str) {
        self.history.push(label, &self.doc);
        self.modified = true;
    }

    fn edit(&mut self, label: &str, f: impl FnOnce(&mut Document)) {
        self.checkpoint(label);
        f(&mut self.doc);
        self.full_refresh = true;
        self.status = label.to_string();
    }

    fn save_to(&mut self, p: PathBuf) {
        match io::save(&self.doc, &p, self.jpeg_quality) {
            Ok(()) => {
                self.status = format!("Saved {}", p.display());
                if io::is_project(&p) || self.doc.layers.len() == 1 {
                    self.modified = false;
                }
                self.path = Some(p);
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    #[cfg(any(target_arch = "wasm32", target_os = "ios"))]
    fn save_dialog(&self, _project: bool) -> Option<PathBuf> {
        None
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    fn save_dialog(&self, project: bool) -> Option<PathBuf> {
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or("Untitled".into());
        let d = rfd::FileDialog::new();
        if project {
            d.add_filter("RoboPhoto Editor project", &["rpe"]).set_file_name(format!("{stem}.rpe")).save_file()
        } else {
            d.add_filter("PNG", &["png"])
                .add_filter("JPEG", &["jpg", "jpeg"])
                .add_filter("WebP", &["webp"])
                .add_filter("TIFF", &["tif", "tiff"])
                .add_filter("BMP", &["bmp"])
                .add_filter("Other", io::EXPORT_EXTENSIONS)
                .set_file_name(format!("{stem}.png"))
                .save_file()
        }
    }

    fn zoom_about(&mut self, factor: f32, about: Option<Vec2>) {
        let new = (self.zoom * factor).clamp(0.02, 64.0);
        let f = new / self.zoom;
        // Keep the point under the cursor still: pan is relative to the canvas centre.
        if let Some(c) = about {
            self.pan = c + (self.pan - c) * f;
        } else {
            self.pan *= f;
        }
        self.zoom = new;
    }

    fn run(&mut self, ctx: &Context, a: Action) {
        if self.run_wild(ctx, &a) || self.run_magic(ctx, &a) || self.run_fun(ctx, &a) {
            return;
        }
        match a {
            Action::New => self.modal = Some(Modal::New { w: self.doc.width, h: self.doc.height, transparent: false }),
            Action::Open if IS_WEB => platform::pick_image(&self.inbox, Target::Open, ctx),
            Action::OpenAsLayer if IS_WEB => platform::pick_image(&self.inbox, Target::Layer, ctx),
            // On a phone, saving means the picture: the Share sheet offers "Save Image" (Photos)
            // and every app to share it with. File ▸ Export still makes a project or other format.
            Action::Save | Action::SaveAs if (IS_WEB || platform::IS_IOS) && platform::is_touch() => {
                self.run_fun(ctx, &Action::Share);
            }
            Action::Save | Action::SaveAs if IS_WEB => self.deliver("rpe"),
            Action::Export if IS_WEB => self.modal = Some(Modal::Export),
            Action::Quit if IS_WEB => {}
            Action::Open => {
                #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
                if let Some(p) = rfd::FileDialog::new().add_filter("Images", io::OPEN_EXTENSIONS).pick_file() {
                    self.open_path(ctx, p);
                }
            }
            Action::OpenAsLayer => {
                #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
                if let Some(p) = rfd::FileDialog::new().add_filter("Images", io::OPEN_EXTENSIONS).pick_file() {
                    match io::load_flat(&p) {
                        Ok(img) => self.edit("Place image", |d| d.add_image_layer(file_name(&p), &img)),
                        Err(e) => self.status = format!("Could not open: {e}"),
                    }
                }
            }
            Action::Save => match self.path.clone().filter(|p| io::is_project(p)) {
                Some(p) => self.save_to(p),
                None => {
                    if let Some(p) = self.save_dialog(true) {
                        self.save_to(p)
                    }
                }
            },
            Action::SaveAs => {
                if let Some(p) = self.save_dialog(true) {
                    self.save_to(p)
                }
            }
            Action::Export => {
                if let Some(p) = self.save_dialog(false) {
                    self.save_to(p)
                }
            }
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::Undo => {
                self.cancel_dialog();
                if self.history.undo(&mut self.doc) {
                    self.full_refresh = true;
                    self.modified = true;
                    self.status = "Undo".into();
                }
            }
            Action::Redo => {
                if self.history.redo(&mut self.doc) {
                    self.full_refresh = true;
                    self.modified = true;
                    self.status = "Redo".into();
                }
            }
            Action::SelectAll => self.edit("Select all", |d| d.select_all()),
            Action::Deselect => self.edit("Deselect", |d| d.select_all()),
            Action::InvertSelection => self.edit("Invert selection", |d| d.invert_selection()),
            Action::DeleteSelected => self.edit("Clear pixels", |d| d.delete_selected()),
            Action::CropToSelection => match self.doc.selection_bounds() {
                Some(r) => self.edit("Crop", |d| d.crop(r)),
                None => self.status = "Make a selection first.".into(),
            },
            Action::ResizeImage => self.modal = Some(Modal::Resize { w: self.doc.width, h: self.doc.height, keep: true }),
            Action::Rotate90 => self.edit("Rotate 90°", |d| d.rotate90()),
            Action::Rotate270 => self.edit("Rotate -90°", |d| d.rotate270()),
            Action::Rotate180 => self.edit("Rotate 180°", |d| d.rotate180()),
            Action::FlipH => self.edit("Flip horizontal", |d| d.flip_h()),
            Action::FlipV => self.edit("Flip vertical", |d| d.flip_v()),
            Action::AddLayer => self.edit("New layer", |d| d.add_layer()),
            Action::DuplicateLayer => self.edit("Duplicate layer", |d| d.duplicate_layer()),
            Action::DeleteLayer => self.edit("Delete layer", |d| d.delete_layer()),
            Action::MergeDown => self.edit("Merge down", |d| d.merge_down()),
            Action::Flatten => self.edit("Flatten", |d| d.flatten()),
            Action::LayerUp => self.edit("Move layer up", |d| d.move_layer_up()),
            Action::LayerDown => self.edit("Move layer down", |d| d.move_layer_down()),
            Action::Adjust(adj) => {
                self.cancel_dialog();
                self.dialog = Some(AdjustDialog { adj, original: self.doc.active_layer().pixels.clone(), preview: true, applied: None });
            }
            Action::Invert => self.edit("Invert", |d| d.apply_to_active(adjust::invert)),
            Action::Grayscale => self.edit("Black & white", |d| d.apply_to_active(adjust::grayscale)),
            Action::Sepia => self.edit("Sepia", |d| d.apply_to_active(adjust::sepia)),
            Action::AutoLevels => self.edit("Auto levels", |d| d.apply_to_active(adjust::auto_levels)),
            Action::AutoEnhance => self.edit("Auto enhance", |d| d.apply_to_active(adjust::auto_enhance)),
            Action::EdgeDetect => self.edit("Find edges", |d| d.apply_to_active(adjust::edge_detect)),
            Action::Emboss => self.edit("Emboss", |d| d.apply_to_active(adjust::emboss)),
            Action::ZoomIn => self.zoom_about(1.25, None),
            Action::ZoomOut => self.zoom_about(0.8, None),
            Action::Fit => self.fit_pending = true,
            Action::ActualSize => {
                self.zoom = 1.0;
                self.pan = Vec2::ZERO;
            }
            Action::ToggleCompare => {
                self.compare = !self.compare;
                self.status = if self.compare { "Drag the divider to compare the original (left) with your edit (right)." } else { "Split view off." }.into();
            }
            Action::CommandPalette => self.palette = Some((String::new(), 0)),
            Action::SwapColors => std::mem::swap(&mut self.fg, &mut self.bg),
            Action::ResetColors => {
                self.fg = [0, 0, 0, 255];
                self.bg = [255, 255, 255, 255];
            }
            Action::SelectTool(t) => self.set_tool(t),
            _ => {} // fun actions are handled by run_fun
        }
    }

    fn set_tool(&mut self, t: Tool) {
        if self.tool == Tool::Crop && t != Tool::Crop {
            self.pending_crop = None;
        }
        self.tool = t;
        self.status = t.info().1.to_string();
    }

    fn cancel_dialog(&mut self) {
        self.cancel_effect();
        self.cancel_magic();
        if let Some(d) = self.dialog.take()
            && d.applied.is_some() {
                self.doc.active_layer_mut().pixels = d.original;
                self.full_refresh = true;
            }
    }

    // ------------------------------------------------------------- input

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if self.palette.is_some() || self.modal.is_some() {
            return;
        }
        let mut actions = Action::all();
        actions.push(Action::CommandPalette);
        // Ctrl+Y is the Windows-style redo.
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y))) {
            self.run(ctx, Action::Redo);
        }
        // More specific (more modifiers) shortcuts first, so Ctrl+Shift+Z isn't eaten by Ctrl+Z.
        actions.sort_by_key(|a| a.shortcut().map_or(0, |s| -(s.modifiers.shift as i32 + s.modifiers.alt as i32)));
        let text_focus = ctx.egui_wants_keyboard_input();
        for a in actions {
            if let Some(s) = a.shortcut() {
                if s.modifiers.is_none() && text_focus {
                    continue;
                }
                if ctx.input_mut(|i| i.consume_shortcut(&s)) {
                    self.run(ctx, a);
                }
            }
        }
        if text_focus {
            return;
        }
        let (keys, mods) = ctx.input(|i| {
            let keys: Vec<Key> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, .. } => Some(*key),
                    _ => None,
                })
                .collect();
            (keys, i.modifiers)
        });
        if mods.command || mods.alt {
            return;
        }
        for key in keys {
            let name = key.name();
            match key {
                Key::OpenBracket => self.brush.size = (self.brush.size / 1.2).max(1.0),
                Key::CloseBracket => self.brush.size = (self.brush.size * 1.2).min(2000.0),
                Key::X => self.run(ctx, Action::SwapColors),
                Key::D => self.run(ctx, Action::ResetColors),
                Key::Enter if self.pending_crop.is_some() => self.apply_crop(),
                Key::Escape => {
                    self.pending_crop = None;
                    self.cancel_dialog();
                }
                _ => {
                    if let Some(t) = Tool::ALL.into_iter().find(|t| t.info().2.is_some_and(|c| c.to_string() == name)) {
                        self.set_tool(t);
                    }
                }
            }
        }
    }

    fn apply_crop(&mut self) {
        if let Some(r) = self.pending_crop.take() {
            self.edit("Crop", |d| d.crop(r));
        }
    }

    // ------------------------------------------------------------- refresh

    fn refresh(&mut self, ctx: &Context) {
        let size_changed = self.display.as_ref().is_none_or(|t| t.size != (self.doc.width, self.doc.height));
        if self.full_refresh || size_changed {
            self.fun.version += 1;
            self.canvas = self.doc.composite();
            let c = &self.canvas;
            self.display = Some(Tiled::new(ctx, "canvas", c.width(), c.height(), &|x, y| over_checker(c, x, y)));
            self.selection_tex = self.doc.selection.as_ref().map(|m| Tiled::new(ctx, "sel", m.width(), m.height(), &|x, y| selection_px(m, x, y)));
            self.histogram = histogram(&self.canvas);
            self.full_refresh = false;
            self.dirty = None;
        } else if let Some(r) = self.dirty.take() {
            self.doc.composite_region(&mut self.canvas, r);
            let c = &self.canvas;
            if let Some(t) = &mut self.display {
                t.update(r, &|x, y| over_checker(c, x, y));
            }
        }
        if self.compare && self.original.as_ref().is_none_or(|(o, _)| o.dimensions() != (self.doc.width, self.doc.height)) {
            self.compare = false;
            self.status = "Split view needs the original canvas size (it was cropped or resized).".into();
        }
    }

    // ------------------------------------------------------------- ui

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let run_cell: std::cell::RefCell<Option<Action>> = Default::default();
        let item = |ui: &mut egui::Ui, a: Action, enabled: bool| {
            let mut b = egui::Button::new(a.label());
            if let Some(s) = a.shortcut() {
                b = b.shortcut_text(ui.ctx().format_shortcut(&s));
            }
            if ui.add_enabled(enabled, b).clicked() {
                *run_cell.borrow_mut() = Some(a);
            }
        };
        let has_sel = self.doc.selection.is_some();
        let can_undo = self.history.can_undo();
        let can_redo = self.history.can_redo();
        let multi = self.doc.layers.len() > 1;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                for a in [Action::New, Action::Open, Action::OpenAsLayer] {
                    item(ui, a, true);
                }
                ui.separator();
                for a in [Action::Save, Action::SaveAs, Action::Export] {
                    item(ui, a, true);
                }
                ui.separator();
                item(ui, Action::Quit, true);
            });
            ui.menu_button("Edit", |ui| {
                item(ui, Action::Undo, can_undo);
                item(ui, Action::Redo, can_redo);
                ui.separator();
                item(ui, Action::DeleteSelected, true);
                item(ui, Action::SwapColors, true);
                item(ui, Action::ResetColors, true);
                ui.separator();
                item(ui, Action::CommandPalette, true);
            });
            ui.menu_button("Image", |ui| {
                ui.menu_button("Adjustments", |ui| {
                    for a in adjustment_presets() {
                        item(ui, Action::Adjust(a), true);
                    }
                    ui.separator();
                    for a in [Action::Invert, Action::Grayscale, Action::Sepia, Action::AutoLevels] {
                        item(ui, a, true);
                    }
                });
                item(ui, Action::AutoEnhance, true);
                ui.separator();
                item(ui, Action::ResizeImage, true);
                item(ui, Action::CropToSelection, has_sel);
                ui.menu_button("Rotate & Flip", |ui| {
                    for a in [Action::Rotate90, Action::Rotate270, Action::Rotate180, Action::FlipH, Action::FlipV] {
                        item(ui, a, true);
                    }
                });
            });
            ui.menu_button("Layer", |ui| {
                item(ui, Action::AddLayer, true);
                item(ui, Action::DuplicateLayer, true);
                item(ui, Action::DeleteLayer, multi);
                ui.separator();
                item(ui, Action::LayerUp, true);
                item(ui, Action::LayerDown, true);
                item(ui, Action::MergeDown, multi);
                item(ui, Action::Flatten, multi);
            });
            ui.menu_button("Select", |ui| {
                item(ui, Action::SelectAll, true);
                item(ui, Action::Deselect, has_sel);
                item(ui, Action::InvertSelection, true);
            });
            ui.menu_button("Filter", |ui| {
                for a in filter_presets() {
                    item(ui, Action::Adjust(a), true);
                }
                ui.separator();
                item(ui, Action::EdgeDetect, true);
                item(ui, Action::Emboss, true);
            });
            ui.menu_button("Fun", |ui| {
                for a in PhotoApp::fun_menu_items() {
                    item(ui, a, true);
                }
            });
            ui.menu_button("Magic", |ui| {
                for a in PhotoApp::magic_menu_items() {
                    item(ui, a, true);
                }
            });
            ui.menu_button("Wild", |ui| {
                for a in PhotoApp::wild_menu_items() {
                    item(ui, a, true);
                }
            });
            ui.menu_button("View", |ui| {
                for a in [Action::ZoomIn, Action::ZoomOut, Action::Fit, Action::ActualSize] {
                    item(ui, a, true);
                }
                ui.separator();
                item(ui, Action::ToggleCompare, self.original.is_some());
            });
            ui.separator();
            if ui.button("✨ Auto Enhance").on_hover_text("One click: fix levels, boost colour, sharpen").clicked() {
                *run_cell.borrow_mut() = Some(Action::AutoEnhance);
            }
            if ui.selectable_label(self.compare, "◧ Before/After").clicked() {
                *run_cell.borrow_mut() = Some(Action::ToggleCompare);
            }
            if ui.button("🔍 Commands (Ctrl+K)").clicked() {
                *run_cell.borrow_mut() = Some(Action::CommandPalette);
            }
        });
        if let Some(a) = run_cell.into_inner() {
            self.run(ui.ctx(), a);
        }
    }

    fn toolbox(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| self.tool_buttons(ui));
    }

    /// Tool buttons and colour swatches (vertical on desktop, a scrolling row on phones).
    fn tool_buttons(&mut self, ui: &mut egui::Ui) {
        {
            for t in Tool::ALL {
                let (icon, name, key) = t.info();
                let tip = match key {
                    Some(k) => format!("{name} ({k})"),
                    None => name.to_string(),
                };
                let size = if self.compact { vec2(40.0, 38.0) } else { vec2(34.0, 30.0) };
                let b = egui::Button::new(egui::RichText::new(icon).size(if self.compact { 20.0 } else { 18.0 })).selected(self.tool == t).min_size(size);
                if ui.add(b).on_hover_text(tip).clicked() {
                    self.set_tool(t);
                }
            }
            ui.add_space(8.0);
            ui.color_edit_button_srgba_unmultiplied(&mut self.fg).on_hover_text("Foreground colour");
            ui.color_edit_button_srgba_unmultiplied(&mut self.bg).on_hover_text("Background colour");
            if ui.small_button("⇄").on_hover_text("Swap colours (X)").clicked() {
                std::mem::swap(&mut self.fg, &mut self.bg);
            }
        }
    }

    /// Phone layout: big one-tap buttons for the most common actions.
    fn quick_bar(&mut self, ui: &mut egui::Ui) {
        let mut run = None;
        egui::ScrollArea::horizontal().id_salt("quick").show(ui, |ui| {
            ui.horizontal(|ui| {
                let can_undo = self.history.can_undo();
                let can_redo = self.history.can_redo();
                if ui.button("📂 Open").clicked() {
                    run = Some(Action::Open);
                }
                if ui.button("💾 Save / Share").on_hover_text("Save to Photos, or send it to an app").clicked() {
                    run = Some(Action::Share);
                }
                if ui.add_enabled(can_undo, egui::Button::new("⟲ Undo")).clicked() {
                    run = Some(Action::Undo);
                }
                if ui.add_enabled(can_redo, egui::Button::new("⟳ Redo")).clicked() {
                    run = Some(Action::Redo);
                }
                if ui.button("✨ Enhance").clicked() {
                    run = Some(Action::AutoEnhance);
                }
                if ui.selectable_label(self.compare, "◧ Compare").clicked() {
                    run = Some(Action::ToggleCompare);
                }
                ui.toggle_value(&mut self.show_panels, "▤ Layers");
                if ui.button("⤢ Fit").clicked() {
                    run = Some(Action::Fit);
                }
            });
        });
        if let Some(a) = run {
            self.run(ui.ctx(), a);
        }
    }

    fn options_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong(self.tool.info().1);
            ui.separator();
            if self.tool.is_brush() {
                ui.add(egui::Slider::new(&mut self.brush.size, 1.0..=1000.0).logarithmic(true).text("Size"));
                if self.tool != Tool::Pencil {
                    ui.add(egui::Slider::new(&mut self.brush.hardness, 0.0..=1.0).text("Hardness"));
                    ui.add(egui::Slider::new(&mut self.brush.flow, 0.01..=1.0).text("Flow"));
                }
                if matches!(self.tool, Tool::Brush | Tool::Pencil) {
                    fun_ui::swatches(ui, &mut self.fg);
                }
                if self.tool == Tool::CloneStamp {
                    ui.toggle_value(&mut self.alt_mode, "📍 Set source").on_hover_text("Then tap the spot to copy from (or Alt+click)");
                    ui.label(if self.clone_source.is_some() { "Source set" } else { "No source yet" });
                }
            }
            match self.tool {
                Tool::Fill | Tool::MagicWand => {
                    ui.add(egui::Slider::new(&mut self.tolerance, 0..=255).text("Tolerance"));
                    ui.checkbox(&mut self.contiguous, "Contiguous");
                }
                Tool::Rectangle | Tool::Ellipse => {
                    ui.checkbox(&mut self.shape_outline, "Outline only");
                    if self.shape_outline {
                        ui.add(egui::Slider::new(&mut self.outline_width, 1.0..=100.0).text("Width"));
                    }
                }
                Tool::Crop => {
                    if self.pending_crop.is_some() {
                        if ui.button("✔ Apply crop (Enter)").clicked() {
                            self.apply_crop();
                        }
                        if ui.button("✖ Cancel (Esc)").clicked() {
                            self.pending_crop = None;
                        }
                    } else {
                        ui.label("Drag on the image to choose the area to keep.");
                    }
                }
                Tool::Gradient => {
                    ui.label("Drag to draw a gradient from foreground to background colour.");
                }
                Tool::Eyedropper => {
                    ui.toggle_value(&mut self.alt_mode, "Pick background colour").on_hover_text("Or Alt+click");
                }
                _ => {}
            }
            if self.compact {
                ui.separator();
                ui.weak(&self.status);
            } else if !IS_WEB {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Slider::new(&mut self.jpeg_quality, 1..=100).text("JPEG quality"));
                });
            }
        });
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::CollapsingHeader::new("Histogram").default_open(true).show(ui, |ui| self.histogram_ui(ui));
            egui::CollapsingHeader::new("Layers").default_open(true).show(ui, |ui| self.layers_ui(ui));
            egui::CollapsingHeader::new("History").default_open(true).show(ui, |ui| self.history_ui(ui));
        });
    }

    fn histogram_ui(&self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 2.0, Color32::from_gray(20));
        let max = self.histogram.iter().flat_map(|h| h.iter()).copied().max().unwrap_or(1).max(1) as f32;
        let colors = [
            Color32::from_rgba_unmultiplied(255, 60, 60, 110),
            Color32::from_rgba_unmultiplied(60, 255, 60, 110),
            Color32::from_rgba_unmultiplied(60, 120, 255, 110),
        ];
        let bw = rect.width() / 256.0;
        for (c, col) in colors.iter().enumerate() {
            for i in 0..256 {
                let v = (self.histogram[c][i] as f32 / max).sqrt();
                let x = rect.left() + i as f32 * bw;
                p.rect_filled(egui::Rect::from_min_max(pos2(x, rect.bottom() - v * rect.height()), pos2(x + bw.max(1.0), rect.bottom())), 0.0, *col);
            }
        }
    }

    fn layers_ui(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<Action> = None;
        ui.horizontal(|ui| {
            if ui.button("➕").on_hover_text("New layer").clicked() {
                action = Some(Action::AddLayer);
            }
            if ui.button("⎘").on_hover_text("Duplicate").clicked() {
                action = Some(Action::DuplicateLayer);
            }
            if ui.button("🗑").on_hover_text("Delete").clicked() {
                action = Some(Action::DeleteLayer);
            }
            if ui.button("⬆").on_hover_text("Move up").clicked() {
                action = Some(Action::LayerUp);
            }
            if ui.button("⬇").on_hover_text("Move down").clicked() {
                action = Some(Action::LayerDown);
            }
            if ui.button("⤓").on_hover_text("Merge down").clicked() {
                action = Some(Action::MergeDown);
            }
        });

        // Properties of the active layer.
        let before = self.doc.clone_meta();
        let mut changed_label: Option<(&str, bool)> = None;
        {
            let layer = &mut self.doc.layers[self.doc.active];
            let r = ui.add(egui::TextEdit::singleline(&mut layer.name).hint_text("Layer name"));
            if r.changed() {
                changed_label = Some(("Rename layer", r.has_focus()));
            }
            let r = ui.add(egui::Slider::new(&mut layer.opacity, 0.0..=1.0).text("Opacity"));
            if r.changed() {
                changed_label = Some(("Layer opacity", r.dragged()));
            }
            let mut blend = layer.blend;
            egui::ComboBox::from_label("Blend").selected_text(blend.name()).show_ui(ui, |ui| {
                for m in BlendMode::ALL {
                    ui.selectable_value(&mut blend, m, m.name());
                }
            });
            if blend != layer.blend {
                layer.blend = blend;
                changed_label = Some(("Blend mode", false));
            }
            if ui.checkbox(&mut layer.lock_alpha, "Lock transparency").changed() {
                changed_label = Some(("Lock transparency", false));
            }
        }
        ui.separator();
        let mut toggle_vis = None;
        let mut select = None;
        for i in (0..self.doc.layers.len()).rev() {
            let l = &self.doc.layers[i];
            ui.horizontal(|ui| {
                let eye = if l.visible { "👁" } else { "  " };
                if ui.small_button(eye).on_hover_text("Show/hide").clicked() {
                    toggle_vis = Some(i);
                }
                let thumb = format!("{}{}", l.name, if l.opacity < 1.0 { format!("  {:.0}%", l.opacity * 100.0) } else { String::new() });
                if ui.selectable_label(i == self.doc.active, thumb).clicked() {
                    select = Some(i);
                }
            });
        }
        if let Some(i) = toggle_vis {
            self.checkpoint("Toggle visibility");
            self.doc.layers[i].visible = !self.doc.layers[i].visible;
            self.full_refresh = true;
        }
        if let Some(i) = select {
            self.cancel_dialog();
            self.doc.active = i;
        }
        if let Some((label, continuing)) = changed_label {
            // One undo step per gesture: skip if we're mid-drag on the same control.
            if !(continuing && self.history.current_label == label) {
                let mut prev = self.doc.clone();
                before.restore_into(&mut prev);
                self.history.push(label, &prev);
            }
            self.modified = true;
            self.full_refresh = true;
        }
        if let Some(a) = action {
            self.run(ui.ctx(), a);
        }
    }

    fn history_ui(&mut self, ui: &mut egui::Ui) {
        let (labels, cur) = self.history.timeline();
        let labels: Vec<String> = labels.into_iter().map(String::from).collect();
        let mut jump = None;
        egui::ScrollArea::vertical().id_salt("history").max_height(220.0).stick_to_bottom(true).show(ui, |ui| {
            for (i, l) in labels.iter().enumerate() {
                let text = if i > cur { egui::RichText::new(l).weak() } else { egui::RichText::new(l) };
                if ui.selectable_label(i == cur, text).clicked() {
                    jump = Some(i);
                }
            }
        });
        if let Some(i) = jump {
            self.cancel_dialog();
            self.history.jump_to(i, &mut self.doc);
            self.full_refresh = true;
        }
    }

    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 0.0, Color32::from_gray(40));
        let img_size = vec2(self.doc.width as f32, self.doc.height as f32);
        // Re-fit when the view changes size (window resized, phone rotated).
        if self.last_view.is_some_and(|v| (v - rect.size()).length() > 40.0) {
            self.fit_pending = true;
        }
        self.last_view = Some(rect.size());
        if self.fit_pending && rect.width() > 10.0 {
            self.zoom = ((rect.width() - 40.0) / img_size.x).min((rect.height() - 40.0) / img_size.y).clamp(0.02, 1.0);
            self.pan = Vec2::ZERO;
            self.fit_pending = false;
        }

        // Two fingers: pinch to zoom and drag to pan. Cancels anything the first finger started.
        let touches = ui.ctx().input(|i| i.multi_touch()).filter(|m| m.num_touches >= 2);
        if let Some(mt) = touches.filter(|_| self.fun.placing.is_some()) {
            self.gesture = true;
            self.placing_gesture(&mt);
        } else if let Some(mt) = touches {
            if !self.gesture {
                if let Drag::Paint(_) | Drag::Move { .. } = std::mem::replace(&mut self.drag, Drag::None) {
                    self.history.discard_last(&mut self.doc);
                    self.full_refresh = true;
                }
                self.drag = Drag::None;
                self.gesture = true;
            }
            self.pan += mt.translation_delta;
            if mt.zoom_delta != 1.0 {
                self.zoom_about(mt.zoom_delta, Some(mt.center_pos - rect.center()));
            }
        } else if self.gesture && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.gesture = false;
        }
        let interact = !self.gesture;

        // Zoom with the wheel (around the cursor), pan with middle mouse or Space+drag.
        let (scroll, pinch, hover, space, alt_key, middle) = ui.ctx().input(|i| {
            (i.smooth_scroll_delta, i.zoom_delta(), i.pointer.hover_pos(), i.key_down(Key::Space), i.modifiers.alt, i.pointer.middle_down())
        });
        let alt = alt_key || self.alt_mode;
        if let Some(h) = hover.filter(|h| interact && rect.contains(*h) && self.fun.placing.is_none()) {
            let about = h - rect.center();
            if pinch != 1.0 {
                self.zoom_about(pinch, Some(about));
            } else if scroll.y != 0.0 {
                self.zoom_about((scroll.y / 200.0).exp(), Some(about));
            }
        }

        let zoom = self.zoom;
        let origin = rect.center() + self.pan - img_size * zoom / 2.0;
        let to_img = |p: Pos2| ((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
        let to_screen = |x: f32, y: f32| origin + vec2(x, y) * zoom;

        // Draw the image (and the original for the before/after split).
        let img_rect = egui::Rect::from_min_size(origin, img_size * self.zoom);
        if self.wild.pop.is_some() {
            self.pop_canvas(ui, &resp, rect);
            return;
        }
        painter.rect_filled(img_rect.expand(1.0), 0.0, Color32::BLACK);
        if let Some(t) = &self.display {
            t.paint(&painter, origin, self.zoom, Color32::WHITE);
        }
        if self.compare
            && let Some((_, orig)) = &self.original {
                let split_x = img_rect.left() + img_rect.width() * self.split;
                let left = painter.with_clip_rect(egui::Rect::from_min_max(rect.min, pos2(split_x, rect.max.y)).intersect(rect));
                orig.paint(&left, origin, self.zoom, Color32::WHITE);
                painter.line_segment([pos2(split_x, img_rect.top()), pos2(split_x, img_rect.bottom())], egui::Stroke::new(2.0, Color32::WHITE));
                painter.text(img_rect.left_top() + vec2(8.0, 8.0), Align2::LEFT_TOP, "BEFORE", egui::FontId::proportional(14.0), Color32::YELLOW);
                painter.text(img_rect.right_top() + vec2(-8.0, 8.0), Align2::RIGHT_TOP, "AFTER", egui::FontId::proportional(14.0), Color32::YELLOW);
            }
        if let Some(t) = &self.selection_tex {
            t.paint(&painter, origin, self.zoom, Color32::WHITE);
        }

        self.wild_overlay(&painter, img_rect);
        // Tilt-to-paint takes over the pointer.
        if self.wild.drip.is_some() {
            self.drip_canvas(ui, &resp, origin);
            return;
        }
        // A sticker or text being positioned takes over the pointer.
        if self.fun.placing.is_some() {
            self.placing_canvas(ui, &resp, origin, rect);
            return;
        }

        // Cursor readout.
        self.cursor = hover.filter(|h| rect.contains(*h)).and_then(|h| {
            let (x, y) = to_img(h);
            (x >= 0.0 && y >= 0.0 && (x as u32) < self.doc.width && (y as u32) < self.doc.height).then_some((x as u32, y as u32))
        });

        // ---- pointer interaction
        let pointer = resp.interact_pointer_pos();
        if interact && (resp.drag_started() || (resp.clicked() && matches!(self.drag, Drag::None))) {
            let p = pointer.map(to_img).unwrap_or((0.0, 0.0));
            if middle || space || self.tool == Tool::Hand {
                self.drag = Drag::Pan;
            } else if self.compare && pointer.is_some_and(|q| (q.x - (img_rect.left() + img_rect.width() * self.split)).abs() < 8.0) {
                self.drag = Drag::Rubber { start: (-1.0, -1.0), now: p }; // dragging the split divider
            } else {
                self.begin_tool(p, alt, resp.clicked());
            }
        }
        if interact
            && (resp.dragged() || resp.clicked())
            && let Some(pp) = pointer {
                let p = to_img(pp);
                match &mut self.drag {
                    Drag::Pan => self.pan += resp.drag_delta(),
                    Drag::Paint(stroke) => {
                        if let Some(r) = stroke.add_point(&mut self.doc, p) {
                            self.dirty = Some(tools::union(self.dirty, r));
                        }
                    }
                    Drag::Rubber { start, now } => {
                        *now = p;
                        if start.0 < 0.0 {
                            self.split = ((pp.x - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0);
                        }
                    }
                    Drag::Move { start, original, offset } => {
                        let o = ((p.0 - start.0).round() as i64, (p.1 - start.1).round() as i64);
                        if o != *offset {
                            *offset = o;
                            self.doc.active_layer_mut().pixels = tools::offset_image(original, o.0, o.1);
                            self.full_refresh = true;
                        }
                    }
                    Drag::None => {}
                }
            }
        if interact && (resp.drag_stopped() || resp.clicked()) {
            self.end_drag();
        }

        // ---- overlays
        let stroke_w = egui::Stroke::new(1.0, Color32::WHITE);
        let stroke_b = egui::Stroke::new(3.0, Color32::from_black_alpha(160));
        if let Drag::Rubber { start, now } = &self.drag
            && start.0 >= 0.0 {
                let r = egui::Rect::from_two_pos(to_screen(start.0, start.1), to_screen(now.0, now.1));
                match self.tool {
                    Tool::Gradient => {
                        painter.line_segment([r.min, r.max], stroke_b);
                        painter.line_segment([to_screen(start.0, start.1), to_screen(now.0, now.1)], stroke_w);
                    }
                    Tool::EllipseSelect | Tool::Ellipse => {
                        let c = r.center();
                        painter.add(egui::Shape::ellipse_stroke(c, r.size() / 2.0, stroke_b));
                        painter.add(egui::Shape::ellipse_stroke(c, r.size() / 2.0, stroke_w));
                    }
                    _ => {
                        painter.rect_stroke(r, 0.0, stroke_b, StrokeKind::Middle);
                        painter.rect_stroke(r, 0.0, stroke_w, StrokeKind::Middle);
                    }
                }
            }
        if let Some(c) = self.pending_crop {
            let r = egui::Rect::from_min_max(to_screen(c.x as f32, c.y as f32), to_screen((c.x + c.w) as f32, (c.y + c.h) as f32));
            let shade = Color32::from_black_alpha(140);
            for outside in [
                egui::Rect::from_min_max(img_rect.min, pos2(img_rect.max.x, r.min.y)),
                egui::Rect::from_min_max(pos2(img_rect.min.x, r.max.y), img_rect.max),
                egui::Rect::from_min_max(pos2(img_rect.min.x, r.min.y), pos2(r.min.x, r.max.y)),
                egui::Rect::from_min_max(pos2(r.max.x, r.min.y), pos2(img_rect.max.x, r.max.y)),
            ] {
                painter.rect_filled(outside, 0.0, shade);
            }
            painter.rect_stroke(r, 0.0, stroke_w, StrokeKind::Middle);
            // Rule-of-thirds guides.
            let thin = egui::Stroke::new(1.0, Color32::from_white_alpha(90));
            for k in [1.0 / 3.0, 2.0 / 3.0] {
                painter.line_segment([pos2(r.left() + r.width() * k, r.top()), pos2(r.left() + r.width() * k, r.bottom())], thin);
                painter.line_segment([pos2(r.left(), r.top() + r.height() * k), pos2(r.right(), r.top() + r.height() * k)], thin);
            }
        }
        if let Some(h) = hover.filter(|h| rect.contains(*h)) {
            if self.tool.is_brush() && !space {
                let rad = self.brush.size * self.zoom / 2.0;
                painter.circle_stroke(h, rad, stroke_b);
                painter.circle_stroke(h, rad, stroke_w);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            } else if self.tool == Tool::Hand || space {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            } else if self.tool != Tool::Move {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if self.tool == Tool::CloneStamp {
                if let (Some(off), Drag::Paint(_)) = (self.clone_offset, &self.drag) {
                    let (x, y) = to_img(h);
                    painter.circle_stroke(to_screen(x + off.0, y + off.1), 4.0, stroke_w);
                } else if let Some(s) = self.clone_source {
                    painter.circle_stroke(to_screen(s.0, s.1), 6.0, stroke_w);
                }
            }
        }
    }

    fn begin_tool(&mut self, p: (f32, f32), alt: bool, click: bool) {
        let inside = p.0 >= 0.0 && p.1 >= 0.0 && (p.0 as u32) < self.doc.width && (p.1 as u32) < self.doc.height;
        let (x, y) = (p.0.max(0.0) as u32, p.1.max(0.0) as u32);
        match self.tool {
            t if t.is_brush() => {
                if t == Tool::CloneStamp {
                    if alt {
                        self.clone_source = Some(p);
                        self.alt_mode = false;
                        self.status = "Clone source set. Now paint where you want to copy to.".into();
                        return;
                    }
                    let Some(src) = self.clone_source else {
                        self.status = "Alt+click to choose where to clone from first.".into();
                        return;
                    };
                    self.clone_offset = Some((src.0 - p.0, src.1 - p.1));
                }
                self.cancel_dialog();
                self.checkpoint(t.info().1);
                let stroke = Stroke::new(t, self.brush, self.fg(), &self.doc, self.clone_offset.unwrap_or((0.0, 0.0)));
                self.drag = Drag::Paint(stroke);
            }
            Tool::Eyedropper if inside => {
                let c = self.canvas.get_pixel(x, y).0;
                if alt {
                    self.bg = c;
                } else {
                    self.fg = c;
                }
            }
            Tool::Fill if inside => {
                let (fg, tol, cont) = (self.fg(), self.tolerance, self.contiguous);
                self.edit("Paint bucket", |d| tools::flood_fill(d, x, y, fg, tol, cont));
            }
            Tool::MagicWand if inside => {
                let mask = tools::similar_region(&self.doc.active_layer().pixels, x, y, self.tolerance, self.contiguous);
                self.edit("Magic wand", |d| d.selection = Some(mask));
            }
            Tool::Move => {
                self.checkpoint("Move layer");
                self.drag = Drag::Move { start: p, original: self.doc.active_layer().pixels.clone(), offset: (0, 0) };
            }
            Tool::RectSelect | Tool::EllipseSelect | Tool::Crop | Tool::Gradient | Tool::Rectangle | Tool::Ellipse => {
                if click {
                    if matches!(self.tool, Tool::RectSelect | Tool::EllipseSelect) && self.doc.selection.is_some() {
                        self.edit("Deselect", |d| d.select_all());
                    }
                    return;
                }
                self.drag = Drag::Rubber { start: (p.0.max(0.0), p.1.max(0.0)), now: p };
            }
            _ => {}
        }
    }

    fn end_drag(&mut self) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Rubber { start, now } if start.0 >= 0.0 => {
                let r = Rect::from_corners(start, now, self.doc.width, self.doc.height);
                let (fg, bg) = (self.fg(), Rgba(self.bg));
                match (self.tool, r) {
                    (Tool::RectSelect, Some(r)) => self.edit("Rectangle select", |d| d.select_rect(r, false)),
                    (Tool::EllipseSelect, Some(r)) => self.edit("Ellipse select", |d| d.select_rect(r, true)),
                    (Tool::Crop, Some(r)) => self.pending_crop = Some(r),
                    (Tool::Gradient, _) => self.edit("Gradient", |d| tools::linear_gradient(d, start, now, fg, bg)),
                    (Tool::Rectangle | Tool::Ellipse, Some(r)) => {
                        let ellipse = self.tool == Tool::Ellipse;
                        let outline = self.shape_outline.then_some(self.outline_width);
                        self.edit("Shape", |d| tools::draw_shape(d, r, ellipse, fg, outline));
                    }
                    _ => {}
                }
            }
            Drag::Paint(_) => {
                self.full_refresh = true; // refresh histogram after the stroke
            }
            _ => {}
        }
    }

    fn adjust_dialog(&mut self, ctx: &Context) {
        let Some(dlg) = &mut self.dialog else { return };
        let mut open = true;
        let mut ok = false;
        let mut cancel = false;
        let mut reset = false;
        egui::Window::new(dlg.adj.name()).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(400.0, 120.0)).show(ctx, |ui| {
            adjustment_controls(ui, &mut dlg.adj);
            ui.separator();
            ui.horizontal(|ui| {
                ui.checkbox(&mut dlg.preview, "Preview");
                if ui.button("Reset").clicked() {
                    reset = true;
                }
            });
            if self.doc.selection.is_some() {
                ui.label("Applies to the selected area only.");
            }
            ui.horizontal(|ui| {
                if ui.button("✔ OK").clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if reset {
            let name = dlg.adj.name();
            if let Some(d) = adjustment_presets().into_iter().chain(filter_presets()).find(|a| a.name() == name) {
                dlg.adj = d;
            }
        }
        // Live preview: re-render only when settings change.
        let want = dlg.preview.then(|| dlg.adj.clone());
        if want != dlg.applied || ok {
            let out = match (&want, ok) {
                (_, true) | (Some(_), _) => {
                    let filtered = dlg.adj.apply(&dlg.original);
                    match &self.doc.selection {
                        None => filtered,
                        Some(m) => {
                            let mut base = dlg.original.clone();
                            crate::document::mix_by_mask(&mut base, &filtered, m);
                            base
                        }
                    }
                }
                _ => dlg.original.clone(),
            };
            self.doc.active_layer_mut().pixels = out;
            dlg.applied = want;
            self.full_refresh = true;
        }
        if ok {
            let dlg = self.dialog.take().unwrap();
            let mut before = self.doc.clone();
            before.active_layer_mut().pixels = dlg.original;
            self.history.push(dlg.adj.name(), &before);
            self.modified = true;
            self.status = format!("Applied {}", dlg.adj.name());
        } else if cancel || !open {
            self.cancel_dialog();
        }
    }

    fn modals(&mut self, ctx: &Context) {
        let Some(m) = &mut self.modal else { return };
        let mut close = false;
        let mut result: Option<Document> = None;
        let mut resize: Option<(u32, u32)> = None;
        let mut quit = false;
        let mut export: Option<&str> = None;
        let mut jpeg_q = self.jpeg_quality;
        let (ar_w, ar_h) = (self.doc.width as f32, self.doc.height as f32);
        let (fgc, bgc) = (self.fg, self.bg);
        egui::Modal::new(egui::Id::unique("modal")).show(ctx, |ui| match m {
            Modal::New { w, h, transparent } => {
                ui.heading("New image");
                ui.horizontal(|ui| {
                    ui.label("Width");
                    ui.add(egui::DragValue::new(w).range(1..=30000).suffix(" px"));
                    ui.label("Height");
                    ui.add(egui::DragValue::new(h).range(1..=30000).suffix(" px"));
                });
                ui.horizontal_wrapped(|ui| {
                    for (name, pw, ph) in [("HD", 1920, 1080), ("4K", 3840, 2160), ("Square", 2048, 2048), ("A4 300dpi", 2480, 3508), ("Instagram", 1080, 1350)] {
                        if ui.small_button(name).clicked() {
                            *w = pw;
                            *h = ph;
                        }
                    }
                });
                ui.checkbox(transparent, "Transparent background");
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        let bg = if *transparent { Rgba([0, 0, 0, 0]) } else { Rgba(bgc) };
                        result = Some(Document::new(*w, *h, bg));
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
                let _ = fgc;
            }
            Modal::Resize { w, h, keep } => {
                ui.heading("Image size");
                ui.horizontal(|ui| {
                    ui.label("Width");
                    if ui.add(egui::DragValue::new(w).range(1..=30000).suffix(" px")).changed() && *keep {
                        *h = ((*w as f32) * ar_h / ar_w).round().max(1.0) as u32;
                    }
                    ui.label("Height");
                    if ui.add(egui::DragValue::new(h).range(1..=30000).suffix(" px")).changed() && *keep {
                        *w = ((*h as f32) * ar_w / ar_h).round().max(1.0) as u32;
                    }
                });
                ui.checkbox(keep, "Keep proportions");
                ui.horizontal(|ui| {
                    for pct in [25, 50, 200] {
                        if ui.small_button(format!("{pct}%")).clicked() {
                            *w = (ar_w * pct as f32 / 100.0).round().max(1.0) as u32;
                            *h = (ar_h * pct as f32 / 100.0).round().max(1.0) as u32;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Resize").clicked() {
                        resize = Some((*w, *h));
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
            Modal::Export => {
                ui.heading("Save a copy");
                ui.label("On iPhone, choose “Save Image” in the Share sheet to put it in Photos.");
                ui.add(egui::Slider::new(&mut jpeg_q, 1..=100).text("JPEG quality"));
                ui.horizontal_wrapped(|ui| {
                    for (label, ext) in [("JPEG (photos)", "jpg"), ("PNG (lossless)", "png"), ("WebP", "webp")] {
                        if ui.button(label).clicked() {
                            export = Some(ext);
                        }
                    }
                });
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            }
            Modal::ConfirmQuit => {
                ui.heading("Unsaved changes");
                ui.label("Your changes will be lost if you quit now.");
                ui.horizontal(|ui| {
                    if ui.button("Quit without saving").clicked() {
                        quit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
        });
        if let Some(d) = result {
            self.set_doc(ctx, d, "New document");
            self.path = None;
            close = true;
        }
        if let Some((w, h)) = resize {
            self.edit("Image size", |d| d.resize(w, h));
            self.fit_pending = true;
            close = true;
        }
        self.jpeg_quality = jpeg_q;
        if let Some(ext) = export {
            self.deliver(ext);
            close = true;
        }
        if quit {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            close = true;
        }
        if close {
            self.modal = None;
        }
    }

    fn command_palette(&mut self, ctx: &Context) {
        let Some((query, sel)) = &mut self.palette else { return };
        let q = query.to_lowercase();
        let matches: Vec<Action> = Action::all().into_iter().filter(|a| q.split_whitespace().all(|w| a.label().to_lowercase().contains(w))).collect();
        let mut run = None;
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (down, up, enter) = ctx.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp), i.key_pressed(Key::Enter)));
        if down {
            *sel = (*sel + 1).min(matches.len().saturating_sub(1));
        }
        if up {
            *sel = sel.saturating_sub(1);
        }
        egui::Window::new("Command palette")
            .title_bar(false)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 60.0))
            .fixed_size(vec2(420.0, 0.0))
            .show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(query).hint_text("Type a command… e.g. blur, crop, levels").desired_width(f32::INFINITY));
                r.request_focus();
                if r.changed() {
                    *sel = 0;
                }
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (i, a) in matches.iter().enumerate().take(40) {
                        let mut text = a.label();
                        if let Some(s) = a.shortcut() {
                            text = format!("{text}    {}", ctx.format_shortcut(&s));
                        }
                        let r = ui.selectable_label(i == *sel, text);
                        if i == *sel {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() {
                            run = Some(a.clone());
                        }
                    }
                });
            });
        if enter {
            run = matches.get(*sel).cloned();
        }
        if run.is_some() {
            close = true;
        }
        if close {
            self.palette = None;
        }
        if let Some(a) = run {
            self.run(ctx, a);
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(format!("{} × {} px", self.doc.width, self.doc.height));
            ui.separator();
            ui.label(format!("{:.0}%", self.zoom * 100.0));
            ui.separator();
            if let Some((x, y)) = self.cursor {
                let p = self.canvas.get_pixel(x.min(self.canvas.width() - 1), y.min(self.canvas.height() - 1));
                ui.label(format!("x {x}, y {y}"));
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(p[0], p[1], p[2], 255));
                ui.label(format!("#{:02X}{:02X}{:02X}  α {}", p[0], p[1], p[2], p[3]));
                ui.separator();
            }
            ui.label(&self.status);
        });
    }
}

trait MetaClone {
    fn clone_meta(&self) -> LayerMeta;
}

/// Lightweight copy of the active layer's properties, used to build undo steps
/// for property edits without copying pixels twice.
struct LayerMeta {
    index: usize,
    name: String,
    opacity: f32,
    blend: BlendMode,
    lock_alpha: bool,
}

impl MetaClone for Document {
    fn clone_meta(&self) -> LayerMeta {
        let l = self.active_layer();
        LayerMeta { index: self.active, name: l.name.clone(), opacity: l.opacity, blend: l.blend, lock_alpha: l.lock_alpha }
    }
}

impl LayerMeta {
    fn restore_into(self, d: &mut Document) {
        let l = &mut d.layers[self.index];
        l.name = self.name;
        l.opacity = self.opacity;
        l.blend = self.blend;
        l.lock_alpha = self.lock_alpha;
    }
}

fn adjustment_controls(ui: &mut egui::Ui, adj: &mut Adjustment) {
    let s = |ui: &mut egui::Ui, v: &mut f32, r: std::ops::RangeInclusive<f32>, name: &str| {
        ui.add(egui::Slider::new(v, r).text(name));
    };
    match adj {
        Adjustment::BrightnessContrast { brightness, contrast } => {
            s(ui, brightness, -100.0..=100.0, "Brightness");
            s(ui, contrast, -100.0..=100.0, "Contrast");
        }
        Adjustment::HueSaturation { hue, saturation, lightness } => {
            s(ui, hue, -180.0..=180.0, "Hue");
            s(ui, saturation, -100.0..=100.0, "Saturation");
            s(ui, lightness, -100.0..=100.0, "Lightness");
        }
        Adjustment::Levels { in_black, in_white, gamma, out_black, out_white } => {
            s(ui, in_black, 0.0..=254.0, "Input black");
            s(ui, in_white, 1.0..=255.0, "Input white");
            ui.add(egui::Slider::new(gamma, 0.1..=5.0).logarithmic(true).text("Midtones (gamma)"));
            s(ui, out_black, 0.0..=255.0, "Output black");
            s(ui, out_white, 0.0..=255.0, "Output white");
            if *in_white <= *in_black {
                *in_white = *in_black + 1.0;
            }
        }
        Adjustment::Exposure { stops } => s(ui, stops, -5.0..=5.0, "Exposure (stops)"),
        Adjustment::TemperatureTint { temperature, tint } => {
            s(ui, temperature, -100.0..=100.0, "Temperature (cool ↔ warm)");
            s(ui, tint, -100.0..=100.0, "Tint (green ↔ magenta)");
        }
        Adjustment::Vibrance { amount } => s(ui, amount, -100.0..=100.0, "Vibrance"),
        Adjustment::Threshold { level } => s(ui, level, 0.0..=255.0, "Level"),
        Adjustment::Posterize { levels } => {
            ui.add(egui::Slider::new(levels, 2..=32).text("Levels"));
        }
        Adjustment::GaussianBlur { sigma } => {
            ui.add(egui::Slider::new(sigma, 0.1..=100.0).logarithmic(true).text("Radius"));
        }
        Adjustment::UnsharpMask { sigma, amount, threshold } => {
            ui.add(egui::Slider::new(sigma, 0.1..=50.0).logarithmic(true).text("Radius"));
            s(ui, amount, 0.0..=5.0, "Amount");
            ui.add(egui::Slider::new(threshold, 0..=255).text("Threshold"));
        }
        Adjustment::Noise { amount } => s(ui, amount, 0.0..=100.0, "Amount"),
        Adjustment::Pixelate { size } => {
            ui.add(egui::Slider::new(size, 2..=200).text("Cell size"));
        }
        Adjustment::Vignette { amount } => s(ui, amount, -100.0..=100.0, "Amount"),
    }
}

fn histogram(img: &RgbaImage) -> [[u32; 256]; 4] {
    let mut h = [[0u32; 256]; 4];
    // Sample at most ~1M pixels so huge images stay fast.
    let step = ((img.width() as u64 * img.height() as u64 / 1_000_000) as usize).max(1);
    for p in img.pixels().step_by(step) {
        if p[3] == 0 {
            continue;
        }
        for c in 0..3 {
            h[c][p[c] as usize] += 1;
        }
        let l = (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) as usize;
        h[3][l.min(255)] += 1;
    }
    h
}

fn stem(name: &str) -> String {
    std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or("Untitled".into())
}

/// Phones have little memory: shrink very large photos on the web build.
fn limit_size(img: RgbaImage, note: &mut String) -> RgbaImage {
    const MAX_SIDE: u32 = 4096;
    let (w, h) = img.dimensions();
    if !IS_WEB || w.max(h) <= MAX_SIDE {
        return img;
    }
    let k = MAX_SIDE as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    *note = format!("(reduced from {w} × {h} to fit in phone memory)");
    image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

impl eframe::App for PhotoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Drag-and-drop: open the first dropped file.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
            if let Some(p) = dropped.into_iter().next() {
                self.open_path(&ctx, p);
            }
        }
        #[cfg(target_arch = "wasm32")]
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let inbox = self.inbox.clone();
            let c = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Ok(bytes) = f.bytes_async().await {
                    inbox.push(platform::Picked { name: f.path().to_string_lossy().into_owned(), bytes, target: Target::Open });
                    c.request_repaint();
                }
            });
        }
        for picked in self.inbox.take() {
            self.open_picked(&ctx, picked);
        }

        // Ask before closing with unsaved changes.
        if ctx.input(|i| i.viewport().close_requested()) && self.modified && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.modal = Some(Modal::ConfirmQuit);
        }

        if let Some(a) = self.finger_taps(&ctx) {
            self.run(&ctx, a);
        }
        self.handle_shortcuts(&ctx);
        self.wild_update(&ctx);
        self.refresh(&ctx);

        let title = format!(
            "{}{} — RoboPhoto Editor",
            self.path.as_ref().map(|p| file_name(p)).unwrap_or("Untitled".into()),
            if self.modified { " •" } else { "" }
        );
        if !IS_WEB && self.last_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        self.compact = ctx.content_rect().width() < 760.0;
        let touch_style = self.compact || IS_WEB;
        if self.style_compact != Some(touch_style) {
            ctx.all_styles_mut(|s| {
                if touch_style {
                    s.spacing.interact_size = vec2(44.0, 34.0);
                    s.spacing.button_padding = vec2(10.0, 6.0);
                    s.spacing.item_spacing = vec2(8.0, 6.0);
                    s.spacing.slider_width = 140.0;
                }
            });
            self.style_compact = Some(touch_style);
        }

        if self.compact {
            egui::Panel::top("menu").show(ui, |ui| {
                egui::ScrollArea::horizontal().id_salt("menu_scroll").show(ui, |ui| self.menu_bar(ui));
            });
            egui::Panel::top("quick").show(ui, |ui| self.quick_bar(ui));
            egui::Panel::top("fun").show(ui, |ui| self.fun_bar(ui));
            egui::Panel::bottom("tools_row").show(ui, |ui| {
                // Every tool visible at once, wrapped onto as many rows as the screen needs.
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| self.tool_buttons(ui));
                ui.add_space(2.0);
            });
            egui::Panel::bottom("options").show(ui, |ui| {
                egui::ScrollArea::horizontal().id_salt("options_scroll").show(ui, |ui| self.options_bar(ui));
            });
            if self.fun.tray != fun_ui::Tray::None {
                egui::Panel::bottom("tray").show(ui, |ui| self.tray_ui(ui));
            }
            if self.magic.panel != magic_ui::Panel::None {
                egui::Panel::bottom("magic").show(ui, |ui| self.magic_panel(ui));
            }
            if self.wild.panel != wild_ui::Panel::None {
                egui::Panel::bottom("wild").show(ui, |ui| self.wild_panel(ui));
            }
            if self.show_panels {
                egui::Panel::right("panels").default_size(240.0).show(ui, |ui| self.right_panel(ui));
            }
        } else {
            egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
            egui::Panel::top("options").show(ui, |ui| self.options_bar(ui));
            egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
            if self.fun.tray != fun_ui::Tray::None {
                egui::Panel::bottom("tray").show(ui, |ui| self.tray_ui(ui));
            }
            if self.magic.panel != magic_ui::Panel::None {
                egui::Panel::bottom("magic").show(ui, |ui| self.magic_panel(ui));
            }
            if self.wild.panel != wild_ui::Panel::None {
                egui::Panel::bottom("wild").show(ui, |ui| self.wild_panel(ui));
            }
            egui::Panel::left("tools").resizable(false).default_size(52.0).show(ui, |ui| self.toolbox(ui));
            egui::Panel::right("panels").default_size(260.0).show(ui, |ui| self.right_panel(ui));
        }
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas_ui(ui));

        self.adjust_dialog(&ctx);
        self.modals(&ctx);
        self.fun_windows(&ctx);
        self.magic_windows(&ctx);
        self.wild_windows(&ctx);
        self.command_palette(&ctx);

        // Upload any pixels changed this frame without waiting for the next input.
        if self.full_refresh || self.dirty.is_some() {
            ctx.request_repaint();
        }
    }
}
