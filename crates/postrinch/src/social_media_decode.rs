//! A stranger's picture made pixels, with limits on what it may take:
//! what it is is found from its bytes, its size is checked before it is
//! decoded, and only what is shown of it is kept.

use std::io::Cursor;

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};

/// The longest side a picture may have, and the most pixels.
const MAX_SIDE: u32 = 20_000;
const MAX_PIXELS: u64 = 64_000_000;

/// The most a decoder may ask for beside the pixels themselves.
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

/// How a picture is shown: alone, beside another, or full size. The sizes
/// are the boxes' (ui/social_media.rs), for a screen of twice the pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    Single,
    Pair,
    Full,
}

impl Shape {
    /// The box it covers, in pixels; `None` to show all of it.
    fn covers(self) -> Option<(u32, u32)> {
        match self {
            Shape::Single => Some((920, 440)),
            Shape::Pair => Some((456, 320)),
            Shape::Full => None,
        }
    }
}

/// The longest side of a picture shown full size.
const FULL_SIDE: u32 = 2400;

/// A picture as it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub pixels: RgbaImage,
    /// Whether the whole of it is smaller than its box, so that it is
    /// drawn at its own size in the middle.
    pub small: bool,
}

/// `bytes` drawn as `shape`; `None` when they are no picture the window
/// draws, or one too large to.
pub fn drawn(bytes: &[u8], shape: Shape) -> Option<Drawn> {
    let picture = decode(bytes)?;
    Some(match shape.covers() {
        None => Drawn {
            pixels: within(picture, FULL_SIDE).into_rgba8(),
            small: false,
        },
        Some(covered) => cover(picture, covered),
    })
}

/// The whole of a picture, turned the way up it says it goes.
pub fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let reader = reader.with_guessed_format().ok()?;
    use ImageFormat::{Gif, Jpeg, Png, WebP};
    if !matches!(reader.format(), Some(Png | Jpeg | Gif | WebP)) {
        return None;
    }
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || width.max(height) > MAX_SIDE || pixels > MAX_PIXELS {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    decoder.set_limits(limits).ok()?;
    // Damaged metadata does not make it less of a picture.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    Some(picture)
}

/// `picture` no longer than `side` on a side.
fn within(picture: DynamicImage, side: u32) -> DynamicImage {
    if picture.width().max(picture.height()) <= side {
        return picture;
    }
    picture.resize(side, side, FilterType::Triangle)
}

/// What of `picture` covers a box of `width` by `height`, from its middle.
fn cover(picture: DynamicImage, (width, height): (u32, u32)) -> Drawn {
    let (w, h) = (picture.width(), picture.height());
    // The boxes are half as large on a screen of one pixel each.
    let small = w <= width / 2 && h <= height / 2;
    if small {
        return Drawn {
            pixels: picture.into_rgba8(),
            small,
        };
    }
    // The part shown, in the box's proportions and the picture's pixels.
    let (by_width, by_height) = (
        u64::from(w) * u64::from(height),
        u64::from(h) * u64::from(width),
    );
    let (cut_w, cut_h) = if by_width > by_height {
        ((by_height / u64::from(height)) as u32, h)
    } else {
        (w, (by_width / u64::from(width)) as u32)
    };
    let (cut_w, cut_h) = (cut_w.max(1), cut_h.max(1));
    let part = picture.crop_imm((w - cut_w) / 2, (h - cut_h) / 2, cut_w, cut_h);
    let part = if cut_w > width {
        part.resize_exact(width, height, FilterType::Triangle)
    } else {
        part
    };
    Drawn {
        pixels: part.into_rgba8(),
        small,
    }
}

#[cfg(test)]
#[path = "social_media_decode_tests.rs"]
mod tests;
