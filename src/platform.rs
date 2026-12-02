//! Differences between the desktop build and the web/iPhone build:
//! picking files to open and handing finished files to the user.

use std::sync::{Arc, Mutex};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

/// What a picked photo is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Open as the document.
    Open,
    /// Add as a new layer.
    Layer,
    /// Add to the collage maker (several photos can be picked).
    Collage,
    /// A photo whose colours to copy (colour match).
    Reference,
    /// Photos to build a mosaic from (several can be picked).
    Mosaic,
    /// The photo to blend in as a ghost.
    Ghost,
}

impl Target {
    /// Can several photos be picked at once?
    pub fn many(self) -> bool {
        matches!(self, Target::Collage | Target::Mosaic)
    }
}

/// A file the user picked, delivered back to the UI thread.
pub struct Picked {
    pub name: String,
    pub bytes: Vec<u8>,
    pub target: Target,
}

/// Files arrive asynchronously on the web, so they go through this shared inbox.
#[derive(Clone, Default)]
pub struct Inbox(Arc<Mutex<Vec<Picked>>>);

impl Inbox {
    pub fn push(&self, p: Picked) {
        if let Ok(mut v) = self.0.lock() {
            v.push(p);
        }
    }
    pub fn take(&self) -> Vec<Picked> {
        self.0.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
    }
}

pub const IS_WEB: bool = cfg!(target_arch = "wasm32");
pub const IS_IOS: bool = cfg!(target_os = "ios");

/// A phone or tablet (touch screen), where saving should go to Photos / the Share sheet.
pub fn is_touch() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web_sys::window().map(|w| w.navigator().max_touch_points() > 0).unwrap_or(false);
    #[cfg(not(target_arch = "wasm32"))]
    IS_IOS
}
/// Web and iPhone: open via a photo picker, save via the Share sheet, keep memory use modest.
pub const PHONE_FILES: bool = IS_WEB || IS_IOS;

/// Show a file picker for images (several for the collage). The result lands in `inbox`.
#[cfg(not(target_os = "ios"))]
pub fn pick_image(inbox: &Inbox, target: Target, ctx: &eframe::egui::Context) {
    let dialog = rfd::AsyncFileDialog::new().add_filter("Images", crate::io::OPEN_EXTENSIONS);
    let inbox = inbox.clone();
    let ctx = ctx.clone();
    let task = async move {
        let files = if target.many() { dialog.pick_files().await.unwrap_or_default() } else { dialog.pick_file().await.into_iter().collect() };
        for file in files {
            let bytes = file.read().await;
            inbox.push(Picked { name: file.file_name(), bytes, target });
            ctx.request_repaint();
        }
    };
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(task);
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || pollster_block_on(task));
}

/// Minimal executor for rfd's async dialog on desktop (it completes on its own thread).
#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
fn pollster_block_on<F: std::future::Future>(f: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[cfg_attr(not(any(target_arch = "wasm32", target_os = "ios")), allow(dead_code))]
pub fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// Phones: open the camera, and open the photo that was taken.
pub const HAS_CAMERA: bool = PHONE_FILES;

/// Web: a hidden `<input type=file capture>` opens the iPhone camera directly.
#[cfg(target_arch = "wasm32")]
pub fn take_photo(inbox: &Inbox, ctx: &eframe::egui::Context) {
    use wasm_bindgen::{JsCast, closure::Closure};
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Some(input) = doc.create_element("input").ok().and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
    input.set_type("file");
    input.set_accept("image/*");
    let _ = input.set_attribute("capture", "environment");
    let _ = input.set_attribute("style", "display:none");
    if let Some(body) = doc.body() {
        let _ = body.append_child(&input);
    }
    let (inbox, ctx, el) = (inbox.clone(), ctx.clone(), input.clone());
    let on_change = Closure::once(move |_: web_sys::Event| {
        if let Some(file) = el.files().and_then(|f| f.get(0)) {
            let name = file.name();
            let promise = file.array_buffer();
            wasm_bindgen_futures::spawn_local(async move {
                if let Ok(buf) = wasm_bindgen_futures::JsFuture::from(promise).await {
                    let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                    inbox.push(Picked { name, bytes, target: Target::Open });
                    ctx.request_repaint();
                }
            });
        }
        el.remove();
    });
    input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
    on_change.forget();
    input.click();
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub fn take_photo(_inbox: &Inbox, _ctx: &eframe::egui::Context) {}

/// A file whose Share sheet couldn't open (Safari only allows it straight after a tap,
/// and big photos can take longer than that to prepare). The app then shows a
/// "Share" button that tries again instantly.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
static SHARE_RETRY: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);
static REPAINT: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

/// Let platform code wake the UI up.
pub fn init(ctx: &eframe::egui::Context) {
    let _ = REPAINT.set(ctx.clone());
    // Web: let the JavaScript helpers wake the app up (a shake, a voice result…).
    #[cfg(target_arch = "wasm32")]
    if let Some(rpe) = js::get(&["rpe"]) {
        let c = ctx.clone();
        let wake = wasm_bindgen::closure::Closure::<dyn Fn()>::new(move || c.request_repaint());
        let _ = js_sys::Reflect::set(&rpe, &"wake".into(), wake.as_ref());
        wake.forget();
    }
}

/// Name of a file waiting for a second tap to share, if any.
pub fn share_waiting() -> Option<String> {
    SHARE_RETRY.lock().ok()?.as_ref().map(|(n, _)| n.clone())
}

/// Try the Share sheet again (call straight from a button tap).
pub fn share_again() {
    let pending = SHARE_RETRY.lock().ok().and_then(|mut p| p.take());
    #[cfg(any(target_arch = "wasm32", target_os = "ios"))]
    if let Some((name, bytes)) = pending {
        let _ = deliver(&name, &bytes);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
    drop(pending);
}

pub fn forget_share() {
    if let Ok(mut p) = SHARE_RETRY.lock() {
        *p = None;
    }
}

/// Web: hand a finished file to the user. On iPhone this opens the Share sheet
/// (so "Save Image" puts it in Photos); elsewhere it downloads the file.
#[cfg(target_arch = "wasm32")]
pub fn deliver(name: &str, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    let err = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let mime = mime_for(name);
    let window = web_sys::window().ok_or("no window")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));

    let fbag = web_sys::FilePropertyBag::new();
    fbag.set_type(mime);
    let file = web_sys::File::new_with_u8_array_sequence_and_options(&parts, name, &fbag).map_err(err)?;
    let share = web_sys::ShareData::new();
    share.set_files(&js_sys::Array::of1(&file));
    let nav = window.navigator();
    let touch = nav.max_touch_points() > 0;
    // Only use the share sheet on touch devices; desktop browsers just download.
    if touch && js_sys::Reflect::has(&nav, &"canShare".into()).unwrap_or(false) && nav.can_share_with_data(&share) {
        let promise = nav.share_with_data(&share);
        let retry = (name.to_string(), bytes.to_vec());
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(e) = wasm_bindgen_futures::JsFuture::from(promise).await {
                // Cancelled by the user is fine; "not allowed" means the tap was too long ago.
                let kind = js_sys::Reflect::get(&e, &"name".into()).ok().and_then(|n| n.as_string()).unwrap_or_default();
                if kind != "AbortError" {
                    if let Ok(mut p) = SHARE_RETRY.lock() {
                        *p = Some(retry);
                    }
                    if let Some(c) = REPAINT.get() {
                        c.request_repaint();
                    }
                }
            }
        });
        return Ok(());
    }

    let bbag = web_sys::BlobPropertyBag::new();
    bbag.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &bbag).map_err(err)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(err)?;
    let doc = window.document().ok_or("no document")?;
    let a: web_sys::HtmlAnchorElement = doc.create_element("a").map_err(err)?.dyn_into().map_err(|_| "anchor")?;
    a.set_href(&url);
    a.set_download(name);
    a.click(); // the object URL is left alive so the download can finish
    Ok(())
}

/// Text pasted from the clipboard, waiting to be picked up by the UI.
static PASTED: Mutex<Option<String>> = Mutex::new(None);

/// Text that arrived from [`paste_text`], if any.
pub fn take_pasted() -> Option<String> {
    PASTED.lock().ok()?.take()
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn set_pasted(text: String) {
    if let Ok(mut p) = PASTED.lock() {
        *p = Some(text);
    }
    if let Some(c) = REPAINT.get() {
        c.request_repaint();
    }
}

/// Web: read the clipboard (Safari shows a small "Paste" bubble to confirm). If the
/// browser refuses, ask for the text in a box instead. The text arrives via [`take_pasted`].
#[cfg(target_arch = "wasm32")]
pub fn paste_text(question: &str) {
    let ask = {
        let question = question.to_string();
        move || {
            if let Some(Ok(Some(t))) = web_sys::window().map(|w| w.prompt_with_message(&question)) {
                set_pasted(t);
            }
        }
    };
    let Some(window) = web_sys::window() else { return };
    let clipboard = js_sys::Reflect::get(&window.navigator(), &"clipboard".into()).ok().filter(|c| !c.is_undefined());
    let read = clipboard.as_ref().and_then(|c| js_sys::Reflect::get(c, &"readText".into()).ok()).and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    match (clipboard, read) {
        (Some(c), Some(f)) => match f.call0(&c).ok().and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) {
            Some(promise) => wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|v| v.as_string()) {
                    Some(t) if !t.trim().is_empty() => set_pasted(t),
                    _ => ask(),
                }
            }),
            None => ask(),
        },
        _ => ask(),
    }
}

/// Elsewhere the text box itself is used for pasting.
#[cfg(not(target_arch = "wasm32"))]
pub fn paste_text(_question: &str) {}

/// Web on a phone: open the Share sheet with some text (to send by Messages etc.).
/// Returns false if that isn't possible here (then copy it instead).
#[cfg(target_arch = "wasm32")]
pub fn share_text(text: &str) -> bool {
    let Some(window) = web_sys::window() else { return false };
    let nav = window.navigator();
    if nav.max_touch_points() == 0 || !js_sys::Reflect::has(&nav, &"share".into()).unwrap_or(false) {
        return false;
    }
    let data = web_sys::ShareData::new();
    data.set_text(text);
    let promise = nav.share_with_data(&data);
    wasm_bindgen_futures::spawn_local(async move {
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    });
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub fn share_text(_text: &str) -> bool {
    false
}

// ---------------------------------------------------------------- sensors, voice, sound
//
// The web build talks to small JavaScript helpers in index.html (`window.rpe`).
// Elsewhere these report "not available" and the app shows on-screen buttons instead.

/// Can the app read the phone's tilt and shakes?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionStatus {
    /// Not asked yet.
    Off,
    /// Waiting for the user to answer the permission question (or for the first reading).
    Asking,
    /// The iPhone needs one more tap before it can ask.
    NeedTap,
    /// The user said no.
    Denied,
    /// This device has no motion sensors (or they're switched off).
    Unavailable,
    On,
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub status: MotionStatus,
    /// Which way is "down" on the screen, length 0 (lying flat) to 1 (held upright).
    pub gravity: (f32, f32),
    /// Counts up by one for every shake.
    pub shakes: u32,
}

#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::{JsCast, JsValue};

    pub fn get(path: &[&str]) -> Option<JsValue> {
        let mut v: JsValue = web_sys::window()?.into();
        for p in path {
            v = js_sys::Reflect::get(&v, &(*p).into()).ok()?;
            if v.is_undefined() || v.is_null() {
                return None;
            }
        }
        Some(v)
    }

    pub fn call(path: &[&str], args: &[JsValue]) -> Option<JsValue> {
        let (name, obj) = path.split_last()?;
        let this = get(obj)?;
        let f = js_sys::Reflect::get(&this, &(*name).into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
        let arr = js_sys::Array::new();
        for a in args {
            arr.push(a);
        }
        f.apply(&this, &arr).ok()
    }

    pub fn num(path: &[&str]) -> f64 {
        get(path).and_then(|v| v.as_f64()).unwrap_or(0.0)
    }

    pub fn text(path: &[&str]) -> String {
        get(path).and_then(|v| v.as_string()).unwrap_or_default()
    }
}

/// A different number every time (for "surprise me" features).
pub fn random_seed() -> u32 {
    #[cfg(target_arch = "wasm32")]
    return (js_sys::Math::random() * u32::MAX as f64) as u32;
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() ^ d.as_secs() as u32).unwrap_or(1)
}

/// Start listening to tilt and shakes (on iPhone this asks permission; call it from a tap).
pub fn motion_start() {
    #[cfg(target_arch = "wasm32")]
    js::call(&["rpe", "motion", "start"], &[]);
}

pub fn motion() -> Motion {
    #[cfg(target_arch = "wasm32")]
    {
        let status = match js::text(&["rpe", "motion", "state"]).as_str() {
            "on" => MotionStatus::On,
            "asking" | "waiting" => MotionStatus::Asking,
            "needtap" => MotionStatus::NeedTap,
            "denied" => MotionStatus::Denied,
            "none" => MotionStatus::Unavailable,
            _ => MotionStatus::Off,
        };
        let gravity = (js::num(&["rpe", "motion", "gx"]) as f32, js::num(&["rpe", "motion", "gy"]) as f32);
        Motion { status, gravity, shakes: js::num(&["rpe", "motion", "shakes"]) as u32 }
    }
    #[cfg(not(target_arch = "wasm32"))]
    Motion { status: MotionStatus::Unavailable, gravity: (0.0, 1.0), shakes: 0 }
}

/// Does this browser have speech recognition at all?
pub fn speech_supported() -> bool {
    #[cfg(target_arch = "wasm32")]
    return js::get(&["rpe", "speech", "supported"]).and_then(|v| v.as_bool()).unwrap_or(false);
    #[cfg(not(target_arch = "wasm32"))]
    false
}

/// Start listening for a spoken command (call it from a tap). False if it couldn't start.
pub fn speech_start() -> bool {
    #[cfg(target_arch = "wasm32")]
    return js::call(&["rpe", "speech", "start"], &[]).and_then(|v| v.as_bool()).unwrap_or(false);
    #[cfg(not(target_arch = "wasm32"))]
    false
}

pub fn speech_stop() {
    #[cfg(target_arch = "wasm32")]
    js::call(&["rpe", "speech", "stop"], &[]);
}

/// Tell the page where the 🎤 button is (in egui points, `None` when it isn't shown),
/// so a tap on it can start listening straight away: iPhones only allow the
/// microphone inside the tap itself.
pub fn speech_button(rect: Option<(f32, f32, f32, f32)>, pixels_per_point: f32) {
    #[cfg(target_arch = "wasm32")]
    {
        let dpr = web_sys::window().map(|w| w.device_pixel_ratio()).unwrap_or(1.0) as f32;
        let k = pixels_per_point / dpr.max(0.1);
        let (x, y, w, h) = rect.map(|(x, y, w, h)| (x * k, y * k, w * k, h * k)).unwrap_or_default();
        js::call(&["rpe", "speech", "setButton"], &[x.into(), y.into(), w.into(), h.into()]);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (rect, pixels_per_point);
}

/// Does the page start and stop listening itself when the 🎤 button is tapped?
/// (The app must not do it as well, or the second call undoes the first.)
pub fn speech_tap_handled() -> bool {
    #[cfg(target_arch = "wasm32")]
    return js::get(&["rpe", "speech", "setButton"]).is_some();
    #[cfg(not(target_arch = "wasm32"))]
    false
}

/// Is the speech recogniser listening right now?
pub fn speech_poll_listening() -> bool {
    #[cfg(target_arch = "wasm32")]
    return js::get(&["rpe", "speech", "listening"]).and_then(|v| v.as_bool()).unwrap_or(false);
    #[cfg(not(target_arch = "wasm32"))]
    false
}

/// What the speech recogniser is up to.
#[derive(Default, Debug)]
pub struct Speech {
    pub listening: bool,
    /// Words heard so far (not final yet).
    pub partial: String,
    /// A finished sentence, if one arrived since the last call.
    pub heard: Option<String>,
    /// Why listening stopped, if it went wrong (e.g. "not-allowed").
    pub error: Option<String>,
}

pub fn speech_poll() -> Speech {
    #[cfg(target_arch = "wasm32")]
    {
        let heard = js::call(&["rpe", "speech", "take"], &[]).and_then(|v| v.as_string()).filter(|t| !t.trim().is_empty());
        let error = Some(js::text(&["rpe", "speech", "error"])).filter(|e| !e.is_empty());
        if error.is_some() {
            if let Some(sp) = js::get(&["rpe", "speech"]) {
                let _ = js_sys::Reflect::set(&sp, &"error".into(), &"".into());
            }
        }
        Speech {
            listening: js::get(&["rpe", "speech", "listening"]).and_then(|v| v.as_bool()).unwrap_or(false),
            partial: js::text(&["rpe", "speech", "interim"]),
            heard,
            error,
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    Speech::default()
}

/// Can this build play sound itself? (Elsewhere the tune is saved as a file instead.)
pub const CAN_PLAY_SOUND: bool = IS_WEB;

/// Play a WAV file (call it from a tap, or iPhone may refuse).
pub fn sound_play(wav: &[u8]) -> bool {
    #[cfg(target_arch = "wasm32")]
    return js::call(&["rpe", "audio", "play"], &[js_sys::Uint8Array::from(wav).into()]).is_some();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = wav;
        false
    }
}

pub fn sound_stop() {
    #[cfg(target_arch = "wasm32")]
    js::call(&["rpe", "audio", "stop"], &[]);
}

/// Seconds into the sound that's playing, or None when nothing is playing.
pub fn sound_time() -> Option<f32> {
    #[cfg(target_arch = "wasm32")]
    {
        let t = js::call(&["rpe", "audio", "time"], &[]).and_then(|v| v.as_f64()).unwrap_or(-1.0);
        return (t >= 0.0).then_some(t as f32);
    }
    #[cfg(not(target_arch = "wasm32"))]
    None
}

/// Why sound didn't start, if it failed.
pub fn sound_error() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return Some(js::text(&["rpe", "audio", "error"])).filter(|e| !e.is_empty());
    #[cfg(not(target_arch = "wasm32"))]
    None
}

// ---------------------------------------------------------------- iPhone app
//
// The native iPhone app is a thin Objective-C shell (ios/Shell/main.m) that starts
// the Rust app and provides the system photo picker and Share sheet.

#[cfg(target_os = "ios")]
mod ios {
    use super::{Inbox, Picked, Target};
    use std::ffi::{CStr, c_char};
    use std::sync::Mutex;

    unsafe extern "C" {
        fn ios_pick_images(limit: i32);
        fn ios_take_photo();
        fn ios_share_file(name: *const c_char, bytes: *const u8, len: usize);
    }

    static PENDING: Mutex<Option<(Inbox, eframe::egui::Context, Target)>> = Mutex::new(None);

    pub fn pick_image(inbox: &Inbox, target: Target, ctx: &eframe::egui::Context) {
        *PENDING.lock().unwrap() = Some((inbox.clone(), ctx.clone(), target));
        unsafe { ios_pick_images(match target {
            Target::Collage => 9,
            Target::Mosaic => 60,
            _ => 1,
        }) };
    }

    pub fn take_photo(inbox: &Inbox, ctx: &eframe::egui::Context) {
        *PENDING.lock().unwrap() = Some((inbox.clone(), ctx.clone(), Target::Open));
        unsafe { ios_take_photo() };
    }

    pub fn deliver(name: &str, bytes: &[u8]) -> Result<(), String> {
        let name = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
        unsafe { ios_share_file(name.as_ptr(), bytes.as_ptr(), bytes.len()) };
        Ok(())
    }

    /// Called by the Objective-C shell when the user picked (or took) a photo.
    /// `_as_layer` is unused: the purpose was remembered when the picker opened.
    ///
    /// # Safety
    /// `name` must be a valid C string and `bytes` must point to `len` readable bytes.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn photo_editor_receive_file(name: *const c_char, bytes: *const u8, len: usize, _as_layer: bool) {
        if name.is_null() || bytes.is_null() {
            return;
        }
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
        let bytes = unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec();
        if let Some((inbox, ctx, target)) = PENDING.lock().unwrap().as_ref() {
            inbox.push(Picked { name, bytes, target: *target });
            ctx.request_repaint();
        }
    }

    /// Entry point called from `main()` in the Objective-C shell.
    #[unsafe(no_mangle)]
    pub extern "C" fn photo_editor_start() {
        let options = eframe::NativeOptions::default();
        // The app id stays the same as before the rename so saved settings are kept.
        let _ = eframe::run_native(
            "Rust Photo Editor",
            options,
            Box::new(|cc| Ok(Box::new(crate::app::PhotoApp::new(cc, None)))),
        );
    }
}

#[cfg(target_os = "ios")]
pub use ios::{deliver, pick_image, take_photo};
