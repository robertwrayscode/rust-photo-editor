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
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        Ok(Document::from_image(decode(&bytes)?))
    }
}

/// Open from raw bytes (used by the web build, where there are no file paths).
pub fn open_bytes(name: &str, bytes: &[u8]) -> Result<Document, String> {
    if is_project(Path::new(name)) {
        load_project(bytes)
    } else {
        Ok(Document::from_image(decode(bytes)?))
    }
}

/// Decode an image and turn it upright using its EXIF orientation
/// (phone photos are often stored sideways with a "rotate me" tag).
pub fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    use image::ImageDecoder;
    let err = |e: image::ImageError| e.to_string();
    let mut decoder = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?.into_decoder().map_err(err)?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(err)?;
    img.apply_orientation(orientation);
    Ok(img.to_rgba8())
}

pub fn load_flat(path: &Path) -> Result<RgbaImage, String> {
    decode(&std::fs::read(path).map_err(|e| e.to_string())?)
}

/// Save: `.rpe` keeps layers, anything else is flattened.
pub fn save(doc: &Document, path: &Path, jpeg_quality: u8) -> Result<(), String> {
    let bytes = encode(doc, &path.to_string_lossy(), jpeg_quality)?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Encode the document for a file called `name` (format from its extension).
pub fn encode(doc: &Document, name: &str, jpeg_quality: u8) -> Result<Vec<u8>, String> {
    let path = Path::new(name);
    if is_project(path) {
        return save_project(doc);
    }
    let img = doc.composite();
    let format = ImageFormat::from_path(path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let res = match format {
        ImageFormat::Jpeg => {
            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, jpeg_quality).encode_image(&rgb)
        }
        ImageFormat::Bmp | ImageFormat::Gif => {
            image::DynamicImage::ImageRgba8(img).to_rgb8().write_to(&mut Cursor::new(&mut out), format)
        }
        _ => img.write_to(&mut Cursor::new(&mut out), format),
    };
    res.map_err(|e| e.to_string())?;
    Ok(out)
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
    fn exif_orientation_is_applied() {
        // 2x1 JPEG with EXIF orientation 6 (rotate 90° clockwise) should come out 1x2.
        let img = RgbaImage::from_pixel(2, 1, Rgba([200, 10, 10, 255]));
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        let mut jpeg = Vec::new();
        use image::ImageEncoder;
        let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut jpeg);
        // Big-endian TIFF block with one Orientation (0x0112) entry = 6.
        // (The encoder adds the "Exif\0\0" header itself.)
        let exif: Vec<u8> = vec![
            0x4D, 0x4D, 0x00, 0x2A, 0x00, 0x00, 0x00, 0x08, 0x00, 0x01, 0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00,
            0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        enc.set_exif_metadata(exif).unwrap();
        enc.write_image(rgb.as_raw(), 2, 1, image::ExtendedColorType::Rgb8).unwrap();
        let out = decode(&jpeg).unwrap();
        assert_eq!(out.dimensions(), (1, 2));
    }

    #[test]
    fn rejects_garbage() {
        assert!(load_project(b"nope").is_err());
    }
}
