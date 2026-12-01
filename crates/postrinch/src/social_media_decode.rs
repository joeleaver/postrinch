//! A stranger's picture made pixels, with limits on what it may take:
//! what it is is found from its bytes, its size is checked before it is
//! decoded, and only what is shown of it is kept.

use std::io::Cursor;
use std::sync::{Condvar, Mutex, PoisonError};

use image::imageops::{FilterType, crop_imm, resize, thumbnail};
use image::metadata::Orientation;
use image::{
    DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader, Limits, Rgba, RgbaImage,
};

/// The longest side a picture may have, and the most pixels.
const MAX_SIDE: u32 = 20_000;
const MAX_PIXELS: u64 = 64_000_000;

/// The most bytes a picture's pixels may come to: as many as the most
/// pixels of eight bits a colour.
const MAX_BYTES: u64 = MAX_PIXELS * 4;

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
/// draws, or one too large to. It is made small before anything else is
/// done with it, so that no second copy of the whole of it is made.
pub fn drawn(bytes: &[u8], shape: Shape) -> Option<Drawn> {
    let _turn = turn();
    let (picture, orientation) = decoded(bytes)?;
    let mut made = match shape.covers() {
        None => Drawn {
            pixels: within(&picture, FULL_SIDE),
            small: false,
        },
        Some(covered) if on_its_side(orientation) => cover(&picture, (covered.1, covered.0)),
        Some(covered) => cover(&picture, covered),
    };
    drop(picture);
    if orientation != Orientation::NoTransforms {
        let mut pixels = DynamicImage::from(made.pixels);
        pixels.apply_orientation(orientation);
        made.pixels = pixels.into_rgba8();
    }
    Some(made)
}

/// The whole of a picture, turned the way up it says it goes.
pub fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let _turn = turn();
    let (mut picture, orientation) = decoded(bytes)?;
    picture.apply_orientation(orientation);
    Some(picture)
}

/// A turn to decode: what takes the memory. Two at a time, whatever asks,
/// on a thread that may wait.
fn turn() -> impl Drop {
    struct Turn;
    impl Drop for Turn {
        fn drop(&mut self) {
            *TAKEN.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
            FREED.notify_one();
        }
    }
    static TAKEN: Mutex<usize> = Mutex::new(0);
    static FREED: Condvar = Condvar::new();
    let taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut taken = FREED
        .wait_while(taken, |taken| *taken >= 2)
        .unwrap_or_else(PoisonError::into_inner);
    *taken += 1;
    Turn
}

/// A picture as it is in `bytes`, and how it is to be turned.
fn decoded(bytes: &[u8]) -> Option<(DynamicImage, Orientation)> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let reader = reader.with_guessed_format().ok()?;
    use ImageFormat::{Gif, Jpeg, Png, WebP};
    if !matches!(reader.format(), Some(Png | Jpeg | Gif | WebP)) {
        return None;
    }
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if !may_be(width, height, decoder.total_bytes()) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    decoder.set_limits(limits).ok()?;
    // Damaged metadata does not make it less of a picture.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Some((DynamicImage::from_decoder(decoder).ok()?, orientation))
}

/// Whether a picture of these sides, and of that many bytes of pixels, is
/// decoded: of more bits to a pixel, only fewer pixels.
fn may_be(width: u32, height: u32, bytes: u64) -> bool {
    let pixels = u64::from(width) * u64::from(height);
    pixels > 0 && width.max(height) <= MAX_SIDE && pixels <= MAX_PIXELS && bytes <= MAX_BYTES
}

fn on_its_side(orientation: Orientation) -> bool {
    use Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
    matches!(
        orientation,
        Rotate90 | Rotate90FlipH | Rotate270 | Rotate270FlipH
    )
}

/// `picture` no longer than `side` on a side.
fn within(picture: &DynamicImage, side: u32) -> RgbaImage {
    let (w, h) = picture.dimensions();
    let longest = w.max(h);
    if longest <= side {
        return picture.to_rgba8();
    }
    let scaled = |of: u32| {
        let of = u64::from(of) * u64::from(side);
        ((of / u64::from(longest)) as u32).max(1)
    };
    shrunk(picture, scaled(w), scaled(h))
}

/// `view` made `width` by `height`, which is smaller. What is made on the
/// way is of the size asked for, not of `view`'s.
fn shrunk<V: GenericImageView<Pixel = Rgba<u8>>>(view: &V, width: u32, height: u32) -> RgbaImage {
    let (w, h) = view.dimensions();
    let (least_w, least_h) = (width * 2, height * 2);
    if w <= least_w && h <= least_h {
        return resize(view, width, height, FilterType::Triangle);
    }
    let nearly = thumbnail(view, w.min(least_w), h.min(least_h));
    resize(&nearly, width, height, FilterType::Triangle)
}

/// What of `picture` covers a box of `width` by `height`, from its middle.
fn cover(picture: &DynamicImage, (width, height): (u32, u32)) -> Drawn {
    let (w, h) = picture.dimensions();
    // The boxes are half as large on a screen of one pixel each.
    let small = w <= width / 2 && h <= height / 2;
    if small {
        return Drawn {
            pixels: picture.to_rgba8(),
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
    let part = crop_imm(picture, (w - cut_w) / 2, (h - cut_h) / 2, cut_w, cut_h);
    let pixels = if cut_w > width {
        shrunk(&*part, width, height)
    } else {
        part.to_image()
    };
    Drawn { pixels, small }
}

#[cfg(test)]
#[path = "social_media_decode_tests.rs"]
mod tests;
