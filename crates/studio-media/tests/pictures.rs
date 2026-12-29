use image::{ImageEncoder, Rgba, RgbaImage};
use studio_media::{decode_picture, prepare_picture, Fit, Limits, PictureOptions};

fn source(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        Rgba([(x % 251) as u8, (y % 241) as u8, ((x + y) % 239) as u8, 255])
    })
}

fn png(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(image.as_raw(), image.width(), image.height(), image::ExtendedColorType::Rgba8)
        .unwrap();
    bytes
}

#[test]
fn crops_to_the_games_power_of_two_shape_and_writes_non_interlaced_png() {
    let out = prepare_picture(
        &png(&source(320, 200)),
        &PictureOptions { width: 64, height: 64, replacement: true, fit: Fit::Crop },
        Limits::default(),
    ).unwrap();
    assert_eq!((out.width, out.height), (64, 64));
    assert_eq!(&out.png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(out.png[28], 0, "PNG must not be interlaced");
    let decoded = decode_picture(&out.png, Limits::default()).unwrap();
    assert_eq!((decoded.width, decoded.height), (64, 64));
    assert!(out.png.len() <= 8 * 1024 * 1024);
}

#[test]
fn contain_preserves_aspect_and_pads_with_transparency() {
    let out = prepare_picture(
        &png(&source(200, 100)),
        &PictureOptions { width: 64, height: 64, replacement: false, fit: Fit::Contain },
        Limits::default(),
    ).unwrap();
    let decoded = decode_picture(&out.png, Limits::default()).unwrap();
    assert_eq!((decoded.width, decoded.height), (64, 64));
    assert_eq!(&decoded.rgba[0..4], &[0, 0, 0, 0]);
    assert_eq!(&decoded.rgba[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 4][3..], &[255]);
}

/// A phone stores the photo as its sensor lies and says beside it which way is up.
#[test]
fn a_jpeg_stands_as_its_camera_says() {
    let lying = image::RgbImage::from_fn(32, 16, |x, _| image::Rgb(if x < 16 { [220, 20, 20] } else { [20, 20, 220] }));
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode_image(&lying).unwrap();
    // EXIF with one entry, the orientation: 6, a quarter turn to the right.
    let mut exif = b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01".to_vec();
    exif.extend_from_slice(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
    jpeg.splice(2..2, exif);

    let standing = decode_picture(&jpeg, Limits::default()).unwrap();
    assert_eq!((standing.width, standing.height), (16, 32));
    let pixel = |y: usize| &standing.rgba[(y * 16 + 8) * 4..][..3];
    assert!(pixel(4)[0] > 180 && pixel(27)[2] > 180, "{:?} {:?}", pixel(4), pixel(27));
}

#[test]
fn reads_jpeg_tga_and_svg() {
    let image = source(32, 16);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&image::DynamicImage::ImageRgba8(image.clone())).unwrap();
    let mut tga = Vec::new();
    image::codecs::tga::TgaEncoder::new(&mut tga)
        .write_image(image.as_raw(), 32, 16, image::ExtendedColorType::Rgba8).unwrap();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="32" height="16" fill="#ff0000"/></svg>"##;
    for bytes in [&jpeg[..], &tga[..], &svg[..]] {
        let picture = decode_picture(bytes, Limits::default()).unwrap();
        assert_eq!((picture.width, picture.height), (32, 16));
    }
}

#[test]
fn refuses_hostile_svg_and_huge_headers() {
    for svg in [
        r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="file:///etc/passwd"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" onclick="alert(1)"><rect width="10" height="10"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a href="https://example.com"><rect width="10" height="10"/></a></svg>"#,
        r#"<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]><svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#,
    ] {
        let error = decode_picture(svg.as_bytes(), Limits::default()).unwrap_err();
        assert_eq!(error.code, "E_SVG_UNSAFE");
    }

    let huge_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1000000000" height="1000000000"><rect width="10" height="10"/></svg>"#;
    assert_eq!(decode_picture(huge_svg, Limits::default()).unwrap_err().code, "E_PICTURE_LIMIT");

    let mut huge_png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    huge_png.extend_from_slice(&u32::MAX.to_be_bytes());
    huge_png.extend_from_slice(&u32::MAX.to_be_bytes());
    huge_png.extend_from_slice(&[8, 6, 0, 0, 0]);
    huge_png.extend_from_slice(&[0; 4]);
    assert_eq!(decode_picture(&huge_png, Limits::default()).unwrap_err().code, "E_PICTURE_LIMIT");

    let limits = Limits { max_input_bytes: 16, ..Limits::default() };
    assert_eq!(decode_picture(&png(&source(32, 16)), limits).unwrap_err().code, "E_PICTURE_LIMIT");
}
