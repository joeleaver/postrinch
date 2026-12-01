//! A pasted picture made ready to upload (docs/ofscp.md "Writing"): the
//! clipboard hands over raw RGBA pixels, which are encoded to PNG. rinch
//! can't say what the clipboard holds without reading it, so it is read on
//! rinch's clipboard thread and encoded on another, never on the window's.

use rinch::clipboard::{ClipboardError, ClipboardResult, ImageData};
use rinch::clipboard::{paste_image_async, paste_text_async};

use crate::off_window::off_thread;

/// Hand `done`, on another thread, the clipboard's picture as PNG: `None`
/// when it holds none, or text that is pasted instead.
pub fn picture(done: impl FnOnce(Result<Option<Vec<u8>>, String>) + Send + 'static) {
    paste_text_async(move |text| {
        // Asked for the picture only then: reading one moves every pixel.
        if pastes_text(&text) {
            done(Ok(None));
            return;
        }
        paste_image_async(move |image| {
            off_thread(
                "social-paste",
                move || as_png(image),
                move |png| done(png.and_then(|p| p)),
            );
        });
    });
}

/// Whether the clipboard's text is what is pasted.
fn pastes_text(text: &ClipboardResult<String>) -> bool {
    text.as_ref().is_ok_and(|t| !t.is_empty())
}

/// The clipboard's answer as PNG, `None` when it holds no picture.
fn as_png(image: ClipboardResult<ImageData<'_>>) -> Result<Option<Vec<u8>>, String> {
    match image {
        Ok(i) => encode_png(i.width, i.height, &i.bytes).map(Some),
        Err(ClipboardError::ContentTypeMismatch | ClipboardError::NotSupported) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The PNG of a `width` × `height` picture given as RGBA bytes, row by
/// row; an error when the bytes are not that picture's.
pub fn encode_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .ok_or("the picture is too large")?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err(format!(
            "the clipboard's picture is not whole ({width}×{height}, {} bytes)",
            rgba.len()
        ));
    }
    let (w, h) = (
        u32::try_from(width).map_err(|_| "the picture is too wide")?,
        u32::try_from(height).map_err(|_| "the picture is too tall")?,
    );
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_picture_becomes_the_same_picture_as_png() {
        let rgba: Vec<u8> = (0..2 * 3 * 4).map(|n| (n * 10) as u8).collect();
        let png = encode_png(2, 3, &rgba).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(png));
        let mut reader = decoder.read_info().unwrap();
        let mut back = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut back).unwrap();
        assert_eq!((info.width, info.height), (2, 3));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(&back[..info.buffer_size()], &rgba[..]);
    }

    #[test]
    fn text_is_pasted_rather_than_a_picture_beside_it() {
        assert!(pastes_text(&Ok("words".into())));
        assert!(!pastes_text(&Ok(String::new())));
        assert!(!pastes_text(&Err(ClipboardError::ContentTypeMismatch)));
    }

    #[test]
    fn a_clipboard_with_no_picture_is_no_trouble() {
        assert_eq!(as_png(Err(ClipboardError::ContentTypeMismatch)), Ok(None));
        assert!(as_png(Err(ClipboardError::NotAvailable)).is_err());
        assert!(
            as_png(Ok(ImageData::new(1, 1, vec![0; 4])))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn pixels_that_are_not_the_whole_picture_are_refused() {
        assert!(encode_png(2, 2, &[0; 15]).is_err());
        assert!(encode_png(0, 2, &[]).is_err());
    }
}
