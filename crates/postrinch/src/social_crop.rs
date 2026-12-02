//! Cropping a profile picture to a square (design/mockups/ofscp-authoring.html,
//! "Profile and avatar"): the picture fills a square frame, is zoomed with
//! a slider and dragged to place, and what the frame shows is what is
//! uploaded. The window part is `ui/social_profile`.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

/// The frame's side on screen, in px.
pub const FRAME: f32 = 128.0;
/// How far the slider zooms in.
pub const MAX_ZOOM: f32 = 4.0;
/// The largest side a cropped picture is uploaded at, in px.
pub const UPLOAD_SIDE: u32 = 512;
/// The largest picture taken, by its side, so a huge one does not hold
/// the window up.
const MAX_SIDE: u32 = 8192;

/// A picture chosen, dropped or pasted, and where it sits in the frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Crop {
    pub width: u32,
    pub height: u32,
    /// 1 fills the frame with the picture's shorter side.
    pub zoom: f32,
    /// Where the picture's top-left corner is, from the frame's, in px on
    /// screen (zero or less: the picture always covers the frame).
    pub x: f32,
    pub y: f32,
}

impl Crop {
    /// A picture `width` × `height`, filling the frame, centred.
    pub fn new(width: u32, height: u32) -> Self {
        let mut crop = Self {
            width: width.max(1),
            height: height.max(1),
            zoom: 1.0,
            x: 0.0,
            y: 0.0,
        };
        let (w, h) = crop.shown();
        crop.x = (FRAME - w) / 2.0;
        crop.y = (FRAME - h) / 2.0;
        crop
    }

    /// Screen px per picture px.
    fn scale(&self) -> f32 {
        FRAME / self.width.min(self.height) as f32 * self.zoom
    }

    /// The picture's size on screen.
    pub fn shown(&self) -> (f32, f32) {
        let s = self.scale();
        (self.width as f32 * s, self.height as f32 * s)
    }

    /// Moved to `x`, `y`, kept covering the frame.
    pub fn moved_to(&self, x: f32, y: f32) -> Self {
        let (w, h) = self.shown();
        Self {
            // `min`: rounding can leave a side a hair under the frame's.
            x: x.clamp((FRAME - w).min(0.0), 0.0),
            y: y.clamp((FRAME - h).min(0.0), 0.0),
            ..self.clone()
        }
    }

    /// Zoomed to `zoom`, about the frame's centre.
    pub fn zoomed(&self, zoom: f32) -> Self {
        let zoom = zoom.clamp(1.0, MAX_ZOOM);
        let by = zoom / self.zoom;
        let centre = FRAME / 2.0;
        let x = centre - (centre - self.x) * by;
        let y = centre - (centre - self.y) * by;
        Self {
            zoom,
            ..self.clone()
        }
        .moved_to(x, y)
    }

    /// The square of the picture the frame shows, in picture px: left,
    /// top, side.
    pub fn square(&self) -> (u32, u32, u32) {
        let s = self.scale();
        let side = ((FRAME / s).round() as u32).clamp(1, self.width.min(self.height));
        let left = ((-self.x / s).round() as u32).min(self.width - side);
        let top = ((-self.y / s).round() as u32).min(self.height - side);
        (left, top, side)
    }

    /// How the picture is placed in the frame, as CSS.
    pub fn style(&self) -> String {
        let (w, h) = self.shown();
        format!(
            "left: {:.1}px; top: {:.1}px; width: {w:.1}px; height: {h:.1}px",
            self.x, self.y
        )
    }
}

/// A picture read from a file's bytes, turned the way up its camera says
/// (the uploaded PNG says nothing of it).
pub fn decode(bytes: &[u8]) -> Result<RgbaImage, String> {
    let unread = |e: image::ImageError| {
        crate::social_said::logged(&e, "That is not a picture Postrinch can read.")
    };
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| unread(e.into()))?
        .into_decoder()
        .map_err(unread)?;
    // Before it is decoded, which takes its size in memory.
    let (width, height) = decoder.dimensions();
    check_side(width, height)?;
    let orientation = decoder.orientation().map_err(unread)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(unread)?;
    picture.apply_orientation(orientation);
    Ok(picture.to_rgba8())
}

/// A picture as the clipboard gives it: its pixels.
pub fn from_pixels(width: u32, height: u32, rgba: Vec<u8>) -> Result<RgbaImage, String> {
    check_side(width, height)?;
    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "The pasted picture could not be read.".to_owned())
}

fn check_side(width: u32, height: u32) -> Result<(), String> {
    if width.max(height) > MAX_SIDE {
        return Err(format!(
            "That picture is too large: at most {MAX_SIDE} px on a side."
        ));
    }
    Ok(())
}

/// What the frame shows of `picture`, as a PNG at most [`UPLOAD_SIDE`]
/// px on a side.
pub fn cropped_png(picture: &RgbaImage, crop: &Crop) -> Result<Vec<u8>, String> {
    let (left, top, side) = crop.square();
    let square = image::imageops::crop_imm(picture, left, top, side, side).to_image();
    let square = if side > UPLOAD_SIDE {
        image::imageops::resize(&square, UPLOAD_SIDE, UPLOAD_SIDE, FilterType::Lanczos3)
    } else {
        square
    };
    png(&square)
}

/// `picture` as a PNG.
pub fn png(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(picture.clone())
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| crate::social_said::logged(&e, "The picture could not be made."))?;
    Ok(out.into_inner())
}

#[cfg(test)]
#[path = "social_crop_tests.rs"]
mod tests;
