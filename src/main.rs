#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

use rust_photo_editor::app;

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
fn main() -> eframe::Result {
    let open = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let make_options = |renderer| eframe::NativeOptions {
        renderer,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("RoboPhoto Editor")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([360.0, 500.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let run = |renderer, open: Option<std::path::PathBuf>| {
        // The app id stays the same as before the rename so saved settings are kept.
        eframe::run_native("Rust Photo Editor", make_options(renderer), Box::new(|cc| Ok(Box::new(app::PhotoApp::new(cc, open)))))
    };
    // Prefer the modern GPU path; fall back to OpenGL on machines where it isn't available.
    match run(eframe::Renderer::Wgpu, open.clone()) {
        Err(e) => {
            eprintln!("GPU renderer unavailable ({e}), falling back to OpenGL");
            run(eframe::Renderer::Glow, open)
        }
        ok => ok,
    }
}

/// Web / iPhone browser entry point (built with `trunk`).
#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;
    eframe::WebLogger::init(log::LevelFilter::Warn).ok();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().expect("no window").document().expect("no document");
        let canvas = document
            .get_element_by_id("the_canvas_id")
            .expect("missing canvas")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("not a canvas");
        // WebGL works on every iPhone; WebGPU is still patchy.
        let options = eframe::WebOptions { renderer: eframe::Renderer::Glow, ..Default::default() };
        let result = eframe::WebRunner::new()
            .start(canvas, options, Box::new(|cc| Ok(Box::new(app::PhotoApp::new(cc, None)))))
            .await;
        if let Some(loading) = document.get_element_by_id("loading") {
            match result {
                Ok(()) => loading.remove(),
                Err(e) => loading.set_inner_html(&format!("<p>Sorry, the editor could not start on this device.</p><pre>{e:?}</pre>")),
            }
        }
    });
}

/// The iPhone app starts from the Xcode project in `ios/` instead (see ios/README.md).
#[cfg(target_os = "ios")]
fn main() {}
