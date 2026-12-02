//! `cargo run --release --example wray_preview -- photo.jpg out_dir`
use rust_photo_editor::wild;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let img = rust_photo_editor::io::decode(&std::fs::read(&args[1]).unwrap()).unwrap();
    let out = std::path::Path::new(&args[2]);
    std::fs::create_dir_all(out).unwrap();
    let t = std::time::Instant::now();
    wild::wray(&img, 7, wild::WrayStyle::default()).save(out.join("wray.png")).unwrap();
    eprintln!("{:?}", t.elapsed());
    wild::wray(&img, 7, wild::WrayStyle { wild: 1.0, ..Default::default() }).save(out.join("wray-wild.png")).unwrap();
    wild::wray(&img, 7, wild::WrayStyle { wild: 0.1, painting_colors: false, ..Default::default() }).save(out.join("wray-own.png")).unwrap();
}
