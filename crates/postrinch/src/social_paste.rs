//! A pasted picture made ready to upload (docs/ofscp.md "Writing"): the
//! clipboard hands over raw RGBA pixels, which are encoded to PNG.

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
    fn pixels_that_are_not_the_whole_picture_are_refused() {
        assert!(encode_png(2, 2, &[0; 15]).is_err());
        assert!(encode_png(0, 2, &[]).is_err());
    }
}
