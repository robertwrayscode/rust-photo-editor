#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

mod app;

fn main() -> eframe::Result {
    let open = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let make_options = |renderer| eframe::NativeOptions {
        renderer,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Rust Photo Editor")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let run = |renderer, open: Option<std::path::PathBuf>| {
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
