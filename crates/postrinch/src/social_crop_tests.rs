use image::Rgba;

use super::*;

#[test]
fn a_new_picture_fills_the_frame_centred() {
    let wide = Crop::new(400, 200);
    assert_eq!(wide.shown(), (256.0, 128.0));
    assert_eq!((wide.x, wide.y), (-64.0, 0.0));
    assert_eq!(wide.square(), (100, 0, 200));
    let tall = Crop::new(100, 300);
    assert_eq!(tall.square(), (0, 100, 100));
}

#[test]
fn the_picture_always_covers_the_frame() {
    let crop = Crop::new(400, 200);
    let far = crop.moved_to(50.0, 50.0);
    assert_eq!((far.x, far.y), (0.0, 0.0));
    let other = crop.moved_to(-1000.0, -1000.0);
    assert_eq!((other.x, other.y), (-128.0, 0.0));
    assert_eq!(other.square(), (200, 0, 200));
}

#[test]
fn zooming_keeps_the_centre_and_its_limits() {
    let crop = Crop::new(200, 200).zoomed(2.0);
    assert_eq!(crop.shown(), (256.0, 256.0));
    assert_eq!((crop.x, crop.y), (-64.0, -64.0));
    assert_eq!(crop.square(), (50, 50, 100));
    assert_eq!(crop.zoomed(10.0).zoom, MAX_ZOOM);
    let out = crop.zoomed(0.2);
    assert_eq!(out.zoom, 1.0);
    assert_eq!((out.x, out.y), (0.0, 0.0));
}

#[test]
fn what_the_frame_shows_is_what_is_cropped() {
    // Left half red, right half blue: placed on the right, the crop is blue.
    let picture = RgbaImage::from_fn(200, 100, |x, _| {
        if x < 100 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 0, 255, 255])
        }
    });
    let crop = Crop::new(200, 100).moved_to(-128.0, 0.0);
    let png = cropped_png(&picture, &crop).unwrap();
    let back = decode(&png).unwrap();
    assert_eq!(back.dimensions(), (100, 100));
    assert_eq!(back.get_pixel(50, 50), &Rgba([0, 0, 255, 255]));
}

#[test]
fn a_large_crop_is_uploaded_smaller() {
    let picture = RgbaImage::new(1200, 1000);
    let png = cropped_png(&picture, &Crop::new(1200, 1000)).unwrap();
    assert_eq!(
        decode(&png).unwrap().dimensions(),
        (UPLOAD_SIDE, UPLOAD_SIDE)
    );
}

#[test]
fn what_is_not_a_picture_says_so() {
    assert!(
        decode(b"not a picture")
            .unwrap_err()
            .contains("not a picture")
    );
}
