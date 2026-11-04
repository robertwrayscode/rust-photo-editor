//! Loading and saving: flat image formats via the `image` crate, plus a
//! native layered project format (`.rpe`) that keeps layers, opacity and blend modes.

use crate::blend::BlendMode;
use crate::document::{Document, Layer};
use image::{ImageFormat, RgbaImage};
use std::io::{Cursor, Read, Write};
use std::path::Path;

const MAGIC: &[u8; 4] = b"RPE1";

pub const OPEN_EXTENSIONS: &[&str] = &[
    "rpe", "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp", "tga", "ico", "pnm", "ppm", "pgm", "qoi", "hdr", "exr",
];
pub const EXPORT_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "tga", "qoi", "gif"];

pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpe"))
}

pub fn open(path: &Path) -> Result<Document, String> {
    if is_project(path) {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        load_project(&bytes)
    } else {
        let img = image::open(path).map_err(|e| e.to_string())?;
        Ok(Document::from_image(img.to_rgba8()))
    }
}

pub fn load_flat(path: &Path) -> Result<RgbaImage, String> {
    Ok(image::open(path).map_err(|e| e.to_string())?.to_rgba8())
}

/// Save: `.rpe` keeps layers, anything else is flattened.
pub fn save(doc: &Document, path: &Path, jpeg_quality: u8) -> Result<(), String> {
    if is_project(path) {
        return std::fs::write(path, save_project(doc)?).map_err(|e| e.to_string());
    }
    let img = doc.composite();
    let format = ImageFormat::from_path(path).map_err(|e| e.to_string())?;
    match format {
        ImageFormat::Jpeg => {
            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
            let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), jpeg_quality);
            enc.encode_image(&rgb).map_err(|e| e.to_string())
        }
        ImageFormat::Bmp | ImageFormat::Gif => {
            image::DynamicImage::ImageRgba8(img).to_rgb8().save_with_format(path, format).map_err(|e| e.to_string())
        }
        _ => img.save_with_format(path, format).map_err(|e| e.to_string()),
    }
}

pub fn save_project(doc: &Document) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&doc.width.to_le_bytes());
    out.extend_from_slice(&doc.height.to_le_bytes());
    out.extend_from_slice(&(doc.layers.len() as u32).to_le_bytes());
    out.extend_from_slice(&(doc.active as u32).to_le_bytes());
    for l in &doc.layers {
        let name = l.name.as_bytes();
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name);
        out.push(l.visible as u8);
        out.push(l.lock_alpha as u8);
        out.extend_from_slice(&l.opacity.to_le_bytes());
        let blend = BlendMode::ALL.iter().position(|b| *b == l.blend).unwrap_or(0) as u8;
        out.push(blend);
        let mut png = Vec::new();
        l.pixels.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|e| e.to_string())?;
        out.extend_from_slice(&(png.len() as u64).to_le_bytes());
        out.write_all(&png).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn load_project(bytes: &[u8]) -> Result<Document, String> {
    let mut r = Cursor::new(bytes);
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic).map_err(|e| e.to_string())?;
    if &magic != MAGIC {
        return Err("Not a Rust Photo Editor project file".into());
    }
    let mut u32_ = || -> Result<u32, String> {
        let mut b = [0u8; 4];
        r.read_exact(&mut b).map_err(|e| e.to_string())?;
        Ok(u32::from_le_bytes(b))
    };
    let (width, height, count, active) = (u32_()?, u32_()?, u32_()?, u32_()?);
    let mut layers = Vec::new();
    for _ in 0..count {
        let n = read_u32(&mut r)? as usize;
        let mut name = vec![0u8; n];
        r.read_exact(&mut name).map_err(|e| e.to_string())?;
        let mut flags = [0u8; 2];
        r.read_exact(&mut flags).map_err(|e| e.to_string())?;
        let mut op = [0u8; 4];
        r.read_exact(&mut op).map_err(|e| e.to_string())?;
        let mut blend = [0u8; 1];
        r.read_exact(&mut blend).map_err(|e| e.to_string())?;
        let mut len = [0u8; 8];
        r.read_exact(&mut len).map_err(|e| e.to_string())?;
        let mut png = vec![0u8; u64::from_le_bytes(len) as usize];
        r.read_exact(&mut png).map_err(|e| e.to_string())?;
        let pixels = image::load_from_memory_with_format(&png, ImageFormat::Png).map_err(|e| e.to_string())?.to_rgba8();
        if pixels.dimensions() != (width, height) {
            return Err("Layer size does not match canvas".into());
        }
        layers.push(Layer {
            name: String::from_utf8_lossy(&name).into_owned(),
            pixels,
            visible: flags[0] != 0,
            lock_alpha: flags[1] != 0,
            opacity: f32::from_le_bytes(op).clamp(0.0, 1.0),
            blend: *BlendMode::ALL.get(blend[0] as usize).unwrap_or(&BlendMode::Normal),
        });
    }
    if layers.is_empty() {
        return Err("Project has no layers".into());
    }
    let active = (active as usize).min(layers.len() - 1);
    Ok(Document { width, height, layers, active, selection: None })
}

fn read_u32(r: &mut Cursor<&[u8]>) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(u32::from_le_bytes(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn project_roundtrip() {
        let mut d = Document::new(3, 2, Rgba([1, 2, 3, 255]));
        d.add_layer();
        d.layers[1].name = "Top ✓".into();
        d.layers[1].opacity = 0.5;
        d.layers[1].blend = BlendMode::Screen;
        d.layers[1].pixels.put_pixel(1, 1, Rgba([9, 8, 7, 6]));
        let bytes = save_project(&d).unwrap();
        let back = load_project(&bytes).unwrap();
        assert_eq!(back.layers.len(), 2);
        assert_eq!(back.layers[1].name, "Top ✓");
        assert_eq!(back.layers[1].blend, BlendMode::Screen);
        assert_eq!(back.layers[1].opacity, 0.5);
        assert_eq!(*back.layers[1].pixels.get_pixel(1, 1), Rgba([9, 8, 7, 6]));
    }

    #[test]
    fn rejects_garbage() {
        assert!(load_project(b"nope").is_err());
    }
}
