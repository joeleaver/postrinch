//! Pictures for the bulk store (bulk.rs): photos as JPEG and logos as
//! PNG, drawn here from a seed (gradients, soft shapes and grain, so they
//! compress as photos do rather than as flat colour), never real images.
//!
//! Drawing and encoding a photo takes milliseconds, so the bulk store
//! draws a small pool of each size once and gives every message its own
//! copy: the pixels repeat, but a JPEG comment segment with the copy's own
//! number makes each one a different file, as every picture in real mail
//! is. A view or cache that keys pictures by their bytes or their `data:`
//! URL sees as many pictures as there are messages.

use std::collections::HashMap;
use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};

use crate::bulk::Rng;

/// How many different drawings of each size are made.
const POOL: u64 = 24;

/// Pictures drawn so far, by size and drawing.
#[derive(Default)]
pub struct Pictures {
    photos: HashMap<(u32, u32, u64), Vec<u8>>,
    logos: HashMap<u64, Vec<u8>>,
}

impl Pictures {
    /// A `width`×`height` JPEG photo, one of the pool's drawings, made a
    /// file of its own by `copy`.
    pub fn photo(&mut self, width: u32, height: u32, seed: u64, copy: u64) -> Vec<u8> {
        let drawing = seed % POOL;
        let base = self
            .photos
            .entry((width, height, drawing))
            .or_insert_with(|| encode(&draw_photo(width, height, drawing), ImageFormat::Jpeg));
        with_comment(base, copy)
    }

    /// A small PNG logo for a sender, the same every time for one seed.
    pub fn logo(&mut self, seed: u64) -> Vec<u8> {
        self.logos
            .entry(seed)
            .or_insert_with(|| encode(&draw_logo(seed), ImageFormat::Png))
            .clone()
    }
}

/// A photo-like drawing: a two-colour gradient, a few soft discs and grain.
fn draw_photo(width: u32, height: u32, seed: u64) -> RgbImage {
    let mut rng =
        Rng::new(seed.wrapping_mul(0x9e37_79b9) ^ u64::from(width) << 20 ^ u64::from(height));
    let top = colour(&mut rng);
    let bottom = colour(&mut rng);
    let discs: Vec<(f32, f32, f32, [u8; 3])> = (0..6)
        .map(|_| {
            (
                rng.unit() * width as f32,
                rng.unit() * height as f32,
                (0.1 + rng.unit() * 0.3) * width.min(height) as f32,
                colour(&mut rng),
            )
        })
        .collect();
    let mut img = RgbImage::new(width, height);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let t = y as f32 / height.max(1) as f32;
        let mut c = [0f32; 3];
        for (i, v) in c.iter_mut().enumerate() {
            *v = f32::from(top[i]) * (1.0 - t) + f32::from(bottom[i]) * t;
        }
        for (cx, cy, r, dc) in &discs {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let a = (1.0 - d / r).clamp(0.0, 1.0) * 0.6;
            for (i, v) in c.iter_mut().enumerate() {
                *v = *v * (1.0 - a) + f32::from(dc[i]) * a;
            }
        }
        let grain = (rng.next() % 17) as f32 - 8.0;
        *px = Rgb(c.map(|v| (v + grain).clamp(0.0, 255.0) as u8));
    }
    img
}

/// A logo: a coloured mark and bars on white, 160×48.
fn draw_logo(seed: u64) -> RgbImage {
    let mut rng = Rng::new(seed ^ 0x10_60);
    let mark = colour(&mut rng);
    let bars = colour(&mut rng);
    RgbImage::from_fn(160, 48, |x, y| {
        let in_mark = (x as i32 - 24).pow(2) + (y as i32 - 24).pow(2) < 18 * 18;
        let in_bar =
            (52..150).contains(&x) && ((14..20).contains(&y) || (28..34).contains(&y) && x < 120);
        if in_mark {
            Rgb(mark)
        } else if in_bar {
            Rgb(bars)
        } else {
            Rgb([255, 255, 255])
        }
    })
}

fn colour(rng: &mut Rng) -> [u8; 3] {
    [rng.next() as u8, rng.next() as u8, rng.next() as u8]
}

fn encode(img: &RgbImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, format)
        .expect("encoding a drawn picture into memory cannot fail");
    out.into_inner()
}

/// `jpeg` with a comment segment (`FF FE`) holding `copy` right after its
/// start-of-image marker: the same picture, a different file.
fn with_comment(jpeg: &[u8], copy: u64) -> Vec<u8> {
    let text = format!("postrinch-demo copy {copy}");
    let len = u16::try_from(text.len() + 2).expect("a short comment");
    let mut out = Vec::with_capacity(jpeg.len() + text.len() + 4);
    out.extend_from_slice(&jpeg[..2]);
    out.extend_from_slice(&[0xff, 0xfe]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    out.extend_from_slice(&jpeg[2..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_differ_but_decode_alike() {
        let mut pictures = Pictures::default();
        let a = pictures.photo(64, 48, 7, 1);
        let b = pictures.photo(64, 48, 7, 2);
        assert_ne!(a, b);
        let da = image::load_from_memory(&a).unwrap().to_rgb8();
        let db = image::load_from_memory(&b).unwrap().to_rgb8();
        assert_eq!((da.width(), da.height()), (64, 48));
        assert_eq!(da, db);
    }

    #[test]
    fn logos_are_pngs() {
        let logo = Pictures::default().logo(3);
        let img = image::load_from_memory_with_format(&logo, ImageFormat::Png).unwrap();
        assert_eq!((img.width(), img.height()), (160, 48));
    }
}
