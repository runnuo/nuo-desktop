//! Hardened off-thread PNG decoding for `UiNode::Image` payloads ([ADR-0011]).

use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, Limits, codecs::png::PngDecoder};

/// Maximum accepted base64 string length (matches `nuo_ui_view::UI_VIEW_MAX_IMAGE_DATA_BYTES`).
pub(crate) const IMAGE_MAX_ENCODED_BYTES: usize = nuo_ui_view::UI_VIEW_MAX_IMAGE_DATA_BYTES;
/// Maximum permitted width or height in pixels for an embedded tool image.
pub(crate) const IMAGE_MAX_EDGE: u32 = 4096;
/// Maximum permitted pixel area (`4096 * 1024`, ~16 MiB RGBA8) for one embedded tool image.
pub(crate) const IMAGE_MAX_PIXELS: u32 = 4_194_304;

/// Tightly packed, premultiplied RGBA8 surface ready for GPU upload.
#[derive(Debug, Clone)]
pub(crate) struct RasterSurface {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<u8>,
}

impl RasterSurface {
    pub(crate) fn byte_len(&self) -> usize {
        self.pixels.len()
    }
}

/// Inspect only the PNG signature and IHDR header before allocating pixel buffers.
pub(crate) fn png_dimensions(base64_png: &str) -> Option<(u32, u32)> {
    let trimmed = base64_png.trim();
    if trimmed.is_empty()
        || trimmed.len() > IMAGE_MAX_ENCODED_BYTES
        || !trimmed.len().is_multiple_of(4)
    {
        return None;
    }
    let prefix = trimmed.as_bytes().get(..44)?;
    let mut header = [0u8; 33];
    if STANDARD.decode_slice(prefix, &mut header).ok()? != header.len()
        || !header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || header[24] > 8
    {
        return None;
    }
    let w = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(header[20..24].try_into().ok()?);
    let area = u64::from(w).checked_mul(u64::from(h))?;
    ((1..=IMAGE_MAX_EDGE).contains(&w)
        && (1..=IMAGE_MAX_EDGE).contains(&h)
        && area <= u64::from(IMAGE_MAX_PIXELS))
    .then_some((w, h))
}

/// Decode a base64-encoded static PNG into premultiplied RGBA8 under strict limits.
pub(crate) fn decode_png_base64(base64_png: &str) -> Result<RasterSurface, &'static str> {
    let size = png_dimensions(base64_png).ok_or("invalid or oversized PNG header")?;
    let raw = STANDARD
        .decode(base64_png.trim())
        .map_err(|_| "invalid base64 image payload")?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(size.0);
    limits.max_image_height = Some(size.1);
    limits.max_alloc = Some(u64::from(IMAGE_MAX_PIXELS) * 4);

    let decoder =
        PngDecoder::with_limits(Cursor::new(raw), limits).map_err(|_| "PNG decoder rejected")?;
    if decoder.dimensions() != size {
        return Err("PNG header dimensions mismatch");
    }
    if decoder.is_apng().map_err(|_| "PNG chunk read failed")? {
        return Err("animated PNG images are not supported");
    }
    let mut rgba = DynamicImage::from_decoder(decoder)
        .map_err(|_| "PNG pixel decode failed")?
        .into_rgba8();

    // PNG stores straight alpha; Optics samples premultiplied texels.
    for pixel in rgba.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha != 255 {
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }

    Ok(RasterSurface {
        width: size.0,
        height: size.1,
        pixels: rgba.into_raw(),
    })
}
