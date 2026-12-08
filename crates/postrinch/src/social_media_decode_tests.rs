use image::Rgba;

use super::*;

fn png(width: u32, height: u32) -> Vec<u8> {
    // Its left third red, its middle green, its right blue.
    let picture = RgbaImage::from_fn(width, height, |x, _| match x * 3 / width {
        0 => Rgba([255, 0, 0, 255]),
        1 => Rgba([0, 255, 0, 255]),
        _ => Rgba([0, 0, 255, 255]),
    });
    encoded(picture.into(), ImageFormat::Png)
}

fn encoded(picture: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[test]
fn a_picture_covers_its_box_from_its_middle() {
    let wide = drawn(&png(4000, 500), Shape::Single).unwrap();
    assert_eq!(wide.pixels.dimensions(), (920, 440));
    assert!(!wide.small);
    let middle = Rgba([0, 255, 0, 255]);
    assert_eq!(*wide.pixels.get_pixel(0, 0), middle);
    assert_eq!(*wide.pixels.get_pixel(919, 439), middle);
    let tall = drawn(&png(300, 3000), Shape::Pair).unwrap();
    assert_eq!(*tall.pixels.get_pixel(0, 0), Rgba([255, 0, 0, 255]));
    // Never made larger than it is.
    assert_eq!(tall.pixels.dimensions(), (300, 210));
}

#[test]
fn one_smaller_than_its_box_is_drawn_as_it_is() {
    let small = drawn(&png(64, 32), Shape::Single).unwrap();
    assert!(small.small);
    assert_eq!(small.pixels.dimensions(), (64, 32));
    assert!(!drawn(&png(64, 300), Shape::Single).unwrap().small);
}

#[test]
fn full_size_is_all_of_it_up_to_a_side() {
    let full = drawn(&png(4800, 1200), Shape::Full).unwrap();
    assert_eq!(full.pixels.dimensions(), (FULL_SIDE, 600));
    let full = drawn(&png(90, 30), Shape::Full).unwrap();
    assert_eq!(full.pixels.dimensions(), (90, 30));
}

#[test]
fn extreme_proportions_still_draw() {
    for (w, h) in [(1, 5000), (5000, 1), (1, 1)] {
        for shape in [Shape::Single, Shape::Pair, Shape::Full] {
            let drawn = drawn(&png(w, h), shape).unwrap();
            let (w, h) = drawn.pixels.dimensions();
            assert!(w > 0 && h > 0);
        }
    }
}

#[test]
fn it_is_what_its_bytes_are_or_nothing() {
    assert!(
        drawn(
            &encoded(DynamicImage::new_rgb8(40, 40), ImageFormat::Jpeg),
            Shape::Pair
        )
        .is_some()
    );
    for not in [
        &b""[..],
        b"<svg xmlns='http://www.w3.org/2000/svg'/>",
        b"MZ\x90\x00",
        b"BM\x3a\x00\x00\x00",
        b"\x89PNG\r\n\x1a\n",
    ] {
        assert!(drawn(not, Shape::Pair).is_none(), "{not:?}");
    }
    let mut cut = png(400, 400);
    cut.truncate(cut.len() / 2);
    assert!(drawn(&cut, Shape::Pair).is_none());
}

#[test]
fn one_that_would_take_too_much_memory_is_not_decoded() {
    // A PNG's head claiming a size its few bytes do not hold.
    let claiming = |w: u32, h: u32| {
        let mut bytes = png(1, 1);
        bytes[16..20].copy_from_slice(&w.to_be_bytes());
        bytes[20..24].copy_from_slice(&h.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        bytes
    };
    assert!(drawn(&claiming(60_000, 60_000), Shape::Single).is_none());
    assert!(drawn(&claiming(20_001, 1), Shape::Single).is_none());
    assert!(drawn(&claiming(10_000, 10_000), Shape::Single).is_none());
}

/// A PNG chunk's checksum.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            }
        })
    })
}

#[test]
fn more_bits_to_a_pixel_allow_fewer_pixels() {
    let bytes = |each: u64| 7000 * 5000 * each;
    assert!(may_be(7000, 5000, bytes(4)));
    assert!(!may_be(7000, 5000, bytes(8)));
    assert!(!may_be(MAX_SIDE + 1, 1, 4) && !may_be(9000, 9000, 4) && !may_be(0, 1, 0));
}

#[test]
fn a_turned_picture_covers_its_box_as_one_that_was_not() {
    // Turned a quarter: what covers the box is of the turned picture.
    let exif: &[u8] = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let jpeg = encoded(DynamicImage::new_rgb8(600, 1800), ImageFormat::Jpeg);
    let turned = [&jpeg[..2], exif, &jpeg[2..]].concat();
    let drawn = drawn(&turned, Shape::Pair).unwrap();
    assert_eq!(drawn.pixels.dimensions(), (456, 320));
}

#[test]
fn a_fitted_picture_is_all_of_it_inside_its_box() {
    // Taller for its width than the box: its height meets the box first.
    let wide = fitted(&png(1600, 1200), (432, 184)).unwrap();
    assert_eq!(wide.dimensions(), (245, 184));
    // All of it: its left edge red, its right edge blue.
    assert_eq!(*wide.get_pixel(0, 92), Rgba([255, 0, 0, 255]));
    assert_eq!(*wide.get_pixel(244, 92), Rgba([0, 0, 255, 255]));
    let long = fitted(&png(4000, 500), (432, 184)).unwrap();
    assert_eq!(long.dimensions(), (432, 54));
    // Inside the box already: as it is, never made larger.
    assert_eq!(
        fitted(&png(90, 30), (432, 184)).unwrap().dimensions(),
        (90, 30)
    );
    for (w, h) in [(1, 5000), (5000, 1)] {
        let (w, h) = fitted(&png(w, h), (432, 184)).unwrap().dimensions();
        assert!(w > 0 && h > 0 && w <= 432 && h <= 184);
    }
    assert!(fitted(b"not a picture", (432, 184)).is_none());
}

#[test]
fn a_turned_picture_fits_its_box_as_it_stands() {
    // 1800 wide and 600 tall in the file, turned a quarter: 600 by 1800.
    let exif: &[u8] = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    let jpeg = encoded(DynamicImage::new_rgb8(1800, 600), ImageFormat::Jpeg);
    let turned = [&jpeg[..2], exif, &jpeg[2..]].concat();
    assert_eq!(fitted(&turned, (432, 184)).unwrap().dimensions(), (61, 184));
}
