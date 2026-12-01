//! Differences between the desktop build and the web/iPhone build:
//! picking files to open and handing finished files to the user.

use std::sync::{Arc, Mutex};

/// A file the user picked, delivered back to the UI thread.
pub struct Picked {
    pub name: String,
    pub bytes: Vec<u8>,
    pub as_layer: bool,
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

/// Show a file picker for images. The result lands in `inbox`.
pub fn pick_image(inbox: &Inbox, as_layer: bool, ctx: &eframe::egui::Context) {
    let dialog = rfd::AsyncFileDialog::new().add_filter("Images", rust_photo_editor::io::OPEN_EXTENSIONS);
    let inbox = inbox.clone();
    let ctx = ctx.clone();
    let task = async move {
        if let Some(file) = dialog.pick_file().await {
            let bytes = file.read().await;
            inbox.push(Picked { name: file.file_name(), bytes, as_layer });
            ctx.request_repaint();
        }
    };
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(task);
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || pollster_block_on(task));
}

/// Minimal executor for rfd's async dialog on desktop (it completes on its own thread).
#[cfg(not(target_arch = "wasm32"))]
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

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        _ => "application/octet-stream",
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
        wasm_bindgen_futures::spawn_local(async move {
            let _ = wasm_bindgen_futures::JsFuture::from(promise).await; // cancelled is fine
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
