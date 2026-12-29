use crate::{Limits, Problem};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA8 pixels, row by row.
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn frames(&self) -> u64 { u64::from(self.width) * u64::from(self.height) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Crop,
    Contain,
    /// The sides are the most it may have: the shape stays, nothing is made larger, and a PNG over the byte limit is
    /// drawn smaller until it is not.
    Within,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureOptions {
    pub width: u32,
    pub height: u32,
    pub replacement: bool,
    pub fit: Fit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedPicture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub source_width: u32,
    pub source_height: u32,
}

fn picture_limit(message: impl Into<String>) -> Problem {
    Problem::new("E_PICTURE_LIMIT", message)
}

fn check_bytes(bytes: &[u8], limits: Limits) -> Result<(), Problem> {
    if bytes.len() > limits.max_input_bytes {
        return Err(picture_limit("This picture is too large to open safely."));
    }
    Ok(())
}

fn check_dimensions(width: u32, height: u32, limits: Limits) -> Result<(), Problem> {
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || width > limits.max_dimension || height > limits.max_dimension
        || pixels > limits.max_pixels
    {
        return Err(picture_limit("This picture's dimensions are too large to open safely."));
    }
    Ok(())
}

fn image_limits(limits: Limits) -> image::Limits {
    let mut out = image::Limits::default();
    out.max_image_width = Some(limits.max_dimension);
    out.max_image_height = Some(limits.max_dimension);
    out.max_alloc = Some(limits.max_pixels.saturating_mul(8).saturating_add(1024 * 1024));
    out
}

fn image_error(error: image::ImageError) -> Problem {
    if matches!(error, image::ImageError::Limits(_)) {
        picture_limit("This picture exceeds the safe opening limits.")
    } else {
        Problem::new("E_PICTURE_DECODE", format!("This picture could not be read: {error}"))
    }
}

fn decode_format(bytes: &[u8], format: ImageFormat, limits: Limits) -> Result<Picture, Problem> {
    check_bytes(bytes, limits)?;
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(image_limits(limits));
    let (width, height) = reader.into_dimensions().map_err(image_error)?;
    check_dimensions(width, height, limits)?;

    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(image_limits(limits));
    let mut decoder = reader.into_decoder().map_err(image_error)?;
    // A camera stores a photo as its sensor lies and says beside it which way is up.
    let orientation = decoder.orientation().map_err(image_error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(image_error)?;
    image.apply_orientation(orientation);
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    check_dimensions(width, height, limits)?;
    Ok(Picture { width, height, rgba: image.into_raw() })
}

pub fn decode_png(bytes: &[u8], limits: Limits) -> Result<Picture, Problem> {
    check_bytes(bytes, limits)?;
    if bytes.len() < 24 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.get(8..12) != Some(&13u32.to_be_bytes()) || bytes.get(12..16) != Some(b"IHDR")
    {
        return Err(Problem::new("E_PICTURE_DECODE", "This PNG has no valid header."));
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().map_err(|_| Problem::new("E_PICTURE_DECODE", "This PNG has no valid header."))?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().map_err(|_| Problem::new("E_PICTURE_DECODE", "This PNG has no valid header."))?);
    check_dimensions(width, height, limits)?;
    decode_format(bytes, ImageFormat::Png, limits)
}

pub fn decode_jpeg(bytes: &[u8], limits: Limits) -> Result<Picture, Problem> {
    decode_format(bytes, ImageFormat::Jpeg, limits)
}

pub fn decode_tga(bytes: &[u8], limits: Limits) -> Result<Picture, Problem> {
    decode_format(bytes, ImageFormat::Tga, limits)
}

fn unsafe_svg() -> Problem {
    Problem::new("E_SVG_UNSAFE", "This SVG contains a link, an external file, a script, or active content.")
}

fn local_urls_only(value: &str) -> bool {
    let mut rest = value;
    while let Some(at) = rest.find("url(") {
        rest = rest[at + 4..].trim_start();
        let Some(end) = rest.find(')') else { return false; };
        let target = &rest[..end];
        if !target.starts_with('#') || target.len() == 1
            || !target[1..].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
        { return false; }
        rest = &rest[end + 1..];
    }
    true
}

/// Deeper nesting overflows the stack of the XML and drawing libraries.
const MAX_SVG_DEPTH: usize = 64;

/// Refuses, before any library looks at the file, what would make drawing it dangerous: deep nesting, very
/// many elements, entities that unfold, and filters (a few bytes of blur or shadow take gigabytes).
/// Drawing still belongs in the locked-in helper.
pub fn check_svg_cheaply(bytes: &[u8], limits: Limits) -> Result<(), Problem> {
    check_bytes(bytes, limits)?;
    // A compressed SVG (.svgz) would be unpacked by the drawing library, unseen.
    if bytes.starts_with(&[0x1f, 0x8b]) || find(bytes, b"<!ENTITY").is_some() {
        return Err(unsafe_svg());
    }
    let filters = || {
        Problem::new(
            "E_SVG_FILTER",
            "Filters (blur, shadow and similar effects) are not supported in SVG pictures. Remove them, or save \
             the picture as PNG.",
        )
    };
    let (mut depth, mut elements, mut at) = (0usize, 0usize, 0usize);
    while let Some(open) = find(&bytes[at..], b"<") {
        at += open;
        let rest = &bytes[at..];
        let skipped: Option<&[u8]> = [(&b"<!--"[..], &b"-->"[..]), (b"<![CDATA[", b"]]>"), (b"<?", b"?>"), (b"<!", b">")]
            .into_iter()
            .find(|(start, _)| rest.starts_with(start))
            .map(|(_, end)| end);
        if let Some(end) = skipped {
            let Some(length) = find(rest, end) else { break };
            at += length + end.len();
            continue;
        }
        // To the `>` that is not inside a quoted value.
        let mut quote = None;
        let Some(length) = rest.iter().position(|&b| match quote {
            Some(open) => {
                if b == open {
                    quote = None;
                }
                false
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                }
                b == b'>'
            }
        }) else {
            break;
        };
        at += length + 1;
        let tag = &rest[1..length];
        if tag.starts_with(b"/") {
            depth = depth.saturating_sub(1);
            continue;
        }
        elements += 1;
        if elements > limits.max_svg_nodes {
            return Err(picture_limit("This SVG has too many elements to open safely."));
        }
        if !tag.ends_with(b"/") {
            depth += 1;
            if depth > MAX_SVG_DEPTH {
                return Err(picture_limit("This SVG's elements are nested too deeply to open safely."));
            }
        }
        if has_filter(&String::from_utf8_lossy(tag).to_ascii_lowercase()) {
            return Err(filters());
        }
    }
    Ok(())
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|w| w == what)
}

/// Whether a start tag (in lower case, without `<` and `>`) is a filter or asks for one.
fn has_filter(tag: &str) -> bool {
    let local = |name: &str| name.rsplit(':').next().unwrap_or("").to_string();
    let (name, mut rest) = tag.split_at(tag.find(|c: char| c.is_ascii_whitespace() || c == '/').unwrap_or(tag.len()));
    let name = local(name);
    if name == "filter" || name.starts_with("fe") {
        return true;
    }
    while let Some((attribute, value)) = rest.split_once('=') {
        let value = value.trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return false };
        let Some((value, after)) = value[1..].split_once(quote) else { return false };
        let attribute = local(attribute.trim_matches(|c: char| c.is_ascii_whitespace() || c == '/'));
        if attribute == "filter" && value.trim() != "none" || attribute == "style" && value.contains("filter") {
            return true;
        }
        rest = after;
    }
    false
}

fn check_svg(text: &str, limits: Limits) -> Result<roxmltree::Document<'_>, Problem> {
    check_svg_cheaply(text.as_bytes(), limits)?;
    if text.contains("<!DOCTYPE") || text.contains("<!ENTITY") {
        return Err(unsafe_svg());
    }
    let doc = roxmltree::Document::parse(text)
        .map_err(|e| Problem::new("E_PICTURE_DECODE", format!("This SVG could not be read: {e}")))?;
    let mut nodes = 0usize;
    for node in doc.descendants() {
        nodes += 1;
        if nodes > limits.max_svg_nodes {
            return Err(picture_limit("This SVG has too many elements to open safely."));
        }
        if node.is_pi() { return Err(unsafe_svg()); }
        if node.is_element() {
            let name = node.tag_name().name().to_ascii_lowercase();
            if matches!(name.as_str(), "script" | "foreignobject" | "image" | "a" | "animate" | "animatemotion" | "animatetransform" | "set" | "handler" | "listener" | "style") {
                return Err(unsafe_svg());
            }
            for attribute in node.attributes() {
                let name = attribute.name().to_ascii_lowercase();
                let value = attribute.value().to_ascii_lowercase();
                if name.starts_with("on") || matches!(name.as_str(), "href" | "src")
                    || attribute.namespace() == Some("http://www.w3.org/1999/xlink")
                    || value.contains("javascript:") || value.contains("expression(")
                    || value.contains("@import") || !local_urls_only(&value)
                {
                    return Err(unsafe_svg());
                }
            }
        }
    }
    Ok(doc)
}

fn render_svg(bytes: &[u8], limits: Limits) -> Result<Picture, Problem> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Problem::new("E_PICTURE_DECODE", "This SVG is not UTF-8 text."))?;
    let doc = check_svg(text, limits)?;
    let mut options = usvg::Options::default();
    options.resources_dir = None;
    options.image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, _, _| None),
        resolve_string: Box::new(|_, _| None),
    };
    let tree = usvg::Tree::from_xmltree(&doc, &options)
        .map_err(|e| Problem::new("E_PICTURE_DECODE", format!("This SVG could not be read: {e}")))?;
    let size = tree.size();
    if !size.width().is_finite() || !size.height().is_finite()
        || size.width() <= 0.0 || size.height() <= 0.0
        || size.width() > limits.max_dimension as f32 || size.height() > limits.max_dimension as f32
        || f64::from(size.width()) * f64::from(size.height()) > limits.max_pixels as f64
    {
        return Err(picture_limit("This SVG's dimensions are too large to open safely."));
    }
    let int_size = size.to_int_size();
    check_dimensions(int_size.width(), int_size.height(), limits)?;
    let mut pixmap = tiny_skia::Pixmap::new(int_size.width(), int_size.height())
        .ok_or_else(|| picture_limit("This SVG is too large to render safely."))?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    let mut rgba = pixmap.take();
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel[0] = 0; pixel[1] = 0; pixel[2] = 0;
        } else if alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    Ok(Picture { width: int_size.width(), height: int_size.height(), rgba })
}

pub fn decode_svg(bytes: &[u8], limits: Limits) -> Result<Picture, Problem> {
    render_svg(bytes, limits)
}

/// Detect PNG, JPEG and SVG by their contents; a remaining input is tried as TGA (which has no magic).
pub fn decode_picture(bytes: &[u8], limits: Limits) -> Result<Picture, Problem> {
    check_bytes(bytes, limits)?;
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return decode_png(bytes, limits); }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) { return decode_jpeg(bytes, limits); }
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(bytes.len());
    if bytes.get(start..).is_some_and(|b| b.starts_with(b"<")) { return decode_svg(bytes, limits); }
    decode_tga(bytes, limits)
}

pub fn encode_png(picture: &Picture) -> Result<Vec<u8>, Problem> {
    check_dimensions(picture.width, picture.height, Limits::default())?;
    let expected = picture.frames().checked_mul(4).and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| picture_limit("This picture is too large to write."))?;
    if picture.rgba.len() != expected {
        return Err(Problem::new("E_PICTURE_DECODE", "The picture's pixel buffer has the wrong size."));
    }
    let opaque = picture.rgba.chunks_exact(4).all(|p| p[3] == 255);
    let (data, color) = if opaque {
        let rgb: Vec<u8> = picture.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        (rgb, image::ExtendedColorType::Rgb8)
    } else {
        (picture.rgba.clone(), image::ExtendedColorType::Rgba8)
    };
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut bytes, image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive,
    ).write_image(&data, picture.width, picture.height, color).map_err(image_error)?;
    Ok(bytes)
}

fn image(picture: &Picture) -> Result<RgbaImage, Problem> {
    RgbaImage::from_raw(picture.width, picture.height, picture.rgba.clone())
        .ok_or_else(|| Problem::new("E_PICTURE_DECODE", "The picture's pixel buffer has the wrong size."))
}

fn fitted(picture: &Picture, width: u32, height: u32, fit: Fit) -> Result<Picture, Problem> {
    if picture.width == width && picture.height == height { return Ok(picture.clone()); }
    let source = image(picture)?;
    let output = match fit {
        Fit::Within => {
            let scale = (f64::from(width) / f64::from(picture.width))
                .min(f64::from(height) / f64::from(picture.height)).min(1.0);
            if scale >= 1.0 { return Ok(picture.clone()); }
            let w = ((f64::from(picture.width) * scale).round() as u32).max(1);
            let h = ((f64::from(picture.height) * scale).round() as u32).max(1);
            image::imageops::resize(&source, w, h, image::imageops::FilterType::Lanczos3)
        }
        Fit::Crop => {
            let source_aspect = f64::from(picture.width) / f64::from(picture.height);
            let target_aspect = f64::from(width) / f64::from(height);
            let (crop_w, crop_h) = if source_aspect > target_aspect {
                (((f64::from(picture.height) * target_aspect).round() as u32).max(1), picture.height)
            } else {
                (picture.width, ((f64::from(picture.width) / target_aspect).round() as u32).max(1))
            };
            let x = (picture.width - crop_w) / 2;
            let y = (picture.height - crop_h) / 2;
            let cropped = image::imageops::crop_imm(&source, x, y, crop_w, crop_h).to_image();
            image::imageops::resize(&cropped, width, height, image::imageops::FilterType::Lanczos3)
        }
        Fit::Contain => {
            let scale = (f64::from(width) / f64::from(picture.width))
                .min(f64::from(height) / f64::from(picture.height));
            let w = ((f64::from(picture.width) * scale).round() as u32).clamp(1, width);
            let h = ((f64::from(picture.height) * scale).round() as u32).clamp(1, height);
            let resized = image::imageops::resize(&source, w, h, image::imageops::FilterType::Lanczos3);
            let mut out = RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 0]));
            image::imageops::overlay(&mut out, &resized, i64::from((width - w) / 2), i64::from((height - h) / 2));
            out
        }
    };
    let (width, height) = output.dimensions();
    Ok(Picture { width, height, rgba: output.into_raw() })
}

pub fn prepare_picture(bytes: &[u8], options: &PictureOptions, limits: Limits) -> Result<PreparedPicture, Problem> {
    let auto = !options.replacement && options.width == 0 && options.height == 0;
    if (!auto && (options.width == 0 || options.height == 0)) || options.width > 2048 || options.height > 2048 {
        return Err(picture_limit("Game pictures must have sides from 1 to 2048 pixels."));
    }
    if options.replacement && (!options.width.is_power_of_two() || !options.height.is_power_of_two()) {
        return Err(Problem::new("E_PICTURE_SHAPE", "A replaced game picture must have power-of-two sides."));
    }
    let source = decode_picture(bytes, limits)?;
    let (width, height) = if auto {
        let longest = source.width.max(source.height);
        if longest > 2048 {
            let scale = 2048.0 / f64::from(longest);
            (((f64::from(source.width) * scale).round() as u32).clamp(1, 2048),
             ((f64::from(source.height) * scale).round() as u32).clamp(1, 2048))
        } else {
            (source.width, source.height)
        }
    } else {
        (options.width, options.height)
    };
    let mut picture = fitted(&source, width, height, options.fit)?;
    let mut png = encode_png(&picture)?;
    let max_bytes = if options.replacement { 8 * 1024 * 1024 } else { 2 * 1024 * 1024 };
    while options.fit == Fit::Within && png.len() > max_bytes {
        // The bytes go about as the pixels do.
        let scale = (max_bytes as f64 / png.len() as f64).sqrt() * 0.95;
        let side = |n: u32| ((f64::from(n) * scale) as u32).max(1);
        picture = fitted(&source, side(picture.width), side(picture.height), options.fit)?;
        png = encode_png(&picture)?;
    }
    if png.len() > max_bytes {
        return Err(picture_limit("The finished PNG is too large for the game. Try a simpler picture."));
    }
    Ok(PreparedPicture {
        png, width: picture.width, height: picture.height,
        source_width: source.width, source_height: source.height,
    })
}

/// A small PNG that fits inside `side` x `side`, keeping the picture whole, for lists.
pub fn thumbnail(bytes: &[u8], side: u32, limits: Limits) -> Result<Vec<u8>, Problem> {
    let source = decode_picture(bytes, limits)?;
    let scale = (f64::from(side) / f64::from(source.width)).min(f64::from(side) / f64::from(source.height)).min(1.0);
    let width = ((f64::from(source.width) * scale).round() as u32).max(1);
    let height = ((f64::from(source.height) * scale).round() as u32).max(1);
    let small = if (source.width, source.height) == (width, height) {
        source
    } else {
        let source_image = image(&source)?;
        let resized = image::imageops::resize(&source_image, width, height, image::imageops::FilterType::Triangle);
        Picture { width, height, rgba: resized.into_raw() }
    };
    let opaque = small.rgba.chunks_exact(4).all(|p| p[3] == 255);
    let (data, color) = if opaque {
        (small.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect::<Vec<u8>>(), image::ExtendedColorType::Rgb8)
    } else {
        (small.rgba.clone(), image::ExtendedColorType::Rgba8)
    };
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::NoFilter,
    ).write_image(&data, small.width, small.height, color).map_err(image_error)?;
    Ok(out)
}
