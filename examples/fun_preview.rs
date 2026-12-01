//! Renders the fun effects on a photo so they can be checked by eye:
//! `cargo run --release --example fun_preview -- photo.jpg out_dir`
use rust_photo_editor::fun;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let img = rust_photo_editor::io::decode(&std::fs::read(&args[1]).unwrap()).unwrap();
    let out = std::path::Path::new(&args[2]);
    std::fs::create_dir_all(out).unwrap();
    if let Some(m) = fun::detect_sky(&img) {
        m.save(out.join("sky-mask.png")).unwrap();
        for s in fun::SkyStyle::ALL {
            fun::replace_sky(&img, &m, s, 0.5, 1).save(out.join(format!("sky-{s:?}.png"))).unwrap();
        }
    }
    let subject = fun::detect_subject(&img);
    subject.save(out.join("subject-mask.png")).unwrap();
    fun::portrait_blur(&img, &subject, 60.0).save(out.join("blur.png")).unwrap();
    for l in fun::Look::ALL {
        fun::apply_look(&img, l, 1.0).save(out.join(format!("look-{l:?}.png"))).unwrap();
    }
    let photos = vec![img.clone(), fun::apply_look(&img, fun::Look::Noir, 1.0), fun::apply_look(&img, fun::Look::Warm, 1.0)];
    for l in fun::Layout::ALL {
        fun::collage(&photos, l, 1000, 1000, 16.0, 20.0, image::Rgba([255, 255, 255, 255])).save(out.join(format!("collage-{l:?}.png"))).unwrap();
    }
    let mut sheet = image::RgbaImage::from_pixel(1600, 1000, image::Rgba([90, 140, 200, 255]));
    let mut all: Vec<fun::Sticker> = fun::Sticker::DRAWN.to_vec();
    all.extend(['😂', '🔥', '🐶', '🍕'].map(fun::Sticker::Emoji));
    for (i, s) in all.iter().enumerate() {
        let st = s.render_sized(image::Rgba([255, 80, 0, 255]), 256, true);
        image::imageops::overlay(&mut sheet, &st, (i % 6) as i64 * 260, (i / 6) as i64 * 300);
    }
    sheet.save(out.join("stickers.png")).unwrap();
}
