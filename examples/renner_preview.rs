//! `cargo run --release --example renner_preview -- photo.jpg out_dir`
use rust_photo_editor::wild::{self, PlankStyle, RennerLayout};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let img = rust_photo_editor::io::decode(&std::fs::read(&args[1]).unwrap()).unwrap();
    let out = std::path::Path::new(&args[2]);
    std::fs::create_dir_all(out).unwrap();
    let mut dots = img.clone();
    for s in 1..6 {
        dots = wild::hollis_spot(&dots, s);
    }
    dots.save(out.join("hollis-dots.png")).unwrap();
    for l in RennerLayout::ALL {
        let t = std::time::Instant::now();
        wild::planks(&img, 7, PlankStyle { layout: l, ..Default::default() }).save(out.join(format!("renner-{l:?}.png"))).unwrap();
        eprintln!("{l:?} {:?}", t.elapsed());
    }
}
