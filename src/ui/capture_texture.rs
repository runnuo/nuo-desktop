//! The active window owns at most two capture textures, including failed loads.
use std::{io::Cursor, sync::Arc};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, Limits, RgbaImage, codecs::png::PngDecoder};
use optics_app::{
    Frame, StartHost,
    gfx::{Device, Format, Image},
    ui::sys::optics_ui,
};

const MAX_ENCODED: usize = 12 * 1024 * 1024;
const MAX_EDGE: u32 = 8192;
const MAX_PIXELS: u32 = 8_388_608;

/// Read just the PNG signature and IHDR. Full validation happens before upload.
pub(crate) fn dimensions(png: &str) -> Option<(u32, u32)> {
    if png.len() > MAX_ENCODED || !png.len().is_multiple_of(4) {
        return None;
    }
    let mut header = [0; 33];
    if STANDARD
        .decode_slice(png.as_bytes().get(..44)?, &mut header)
        .ok()?
        != header.len()
        || !header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || header[24] > 8
    {
        return None;
    }
    let w = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(header[20..24].try_into().ok()?);
    ((1..=MAX_EDGE).contains(&w) && (1..=MAX_EDGE).contains(&h) && w * h <= MAX_PIXELS)
        .then_some((w, h))
}

fn decode(png: &str) -> Option<RgbaImage> {
    let size = dimensions(png)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(size.0);
    limits.max_image_height = Some(size.1);
    limits.max_alloc = Some(u64::from(MAX_PIXELS) * 4);
    let decoder = PngDecoder::with_limits(Cursor::new(STANDARD.decode(png).ok()?), limits).ok()?;
    if decoder.dimensions() != size || decoder.is_apng().ok()? {
        return None;
    }
    let mut rgba = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    // PNG stores straight alpha. Optics samples premultiplied texels.
    for pixel in rgba.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha != 255 {
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
    Some(rgba)
}

#[derive(Default)]
pub(crate) struct CaptureTextures {
    entries: Vec<(Arc<str>, Option<Image>)>,
    device: Option<Device>,
    ui: *mut optics_ui,
}

impl CaptureTextures {
    pub(crate) fn start(&mut self, host: StartHost) {
        self.stop();
        self.ui = host.ui().as_raw();
        self.device = host.try_optics_gfx_device();
    }

    /// Run from the stop hook while the window still owns the borrowed device.
    pub(crate) fn stop(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn sync(&mut self, before: Option<&Arc<str>>, after: Option<&Arc<str>>) {
        let active = [before, after];
        self.entries
            .retain(|(key, _)| active.into_iter().flatten().any(|p| Arc::ptr_eq(p, key)));
        for png in active.into_iter().flatten() {
            if self.entries.iter().any(|(key, _)| Arc::ptr_eq(key, png)) {
                continue;
            }
            let image = self.device.as_ref().and_then(|device| {
                let rgba = decode(png)?;
                Image::from_bytes(
                    device,
                    rgba.width(),
                    rgba.height(),
                    Format::Rgba8Unorm,
                    &rgba,
                )
                .ok()
            });
            self.entries.push((Arc::clone(png), image));
        }
    }

    pub(crate) fn paint(&self, f: &mut Frame<'_>, png: &Arc<str>, width: f32, height: f32) -> bool {
        let Some((_, Some(image))) = self.entries.iter().find(|(key, _)| Arc::ptr_eq(key, png))
        else {
            return false;
        };
        if self.ui != f.as_raw()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.
            || height <= 0.
        {
            return false;
        }
        // SAFETY: the frame belongs to the UI that supplied the device, the
        // cache holds this immutable image through the call, and the draw
        // list retains its own reference. No raw handle escapes this call.
        #[allow(unsafe_code)]
        unsafe {
            f.image_rounded(image.as_raw().cast(), width, height, 8.)
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    fn fixture() -> Vec<u8> {
        let mut bytes = vec![];
        PngEncoder::new(&mut bytes)
            .write_image(&[200, 100, 255, 128], 1, 1, ExtendedColorType::Rgba8)
            .unwrap();
        bytes
    }

    #[test]
    fn capture_png_rejects_oversized_headers_before_pixel_allocation() {
        let mut bytes = fixture();
        for (w, h) in [(0u32, 1u32), (1, 8193), (u32::MAX, u32::MAX), (4096, 2049)] {
            bytes[16..20].copy_from_slice(&w.to_be_bytes());
            bytes[20..24].copy_from_slice(&h.to_be_bytes());
            assert_eq!(dimensions(&STANDARD.encode(&bytes)), None);
        }
        assert!(dimensions("not a PNG").is_none());
        let mut oversized = STANDARD.encode(fixture());
        oversized.push_str(&"A".repeat(MAX_ENCODED));
        assert!(dimensions(&oversized).is_none());
    }

    #[test]
    fn capture_png_premultiplies_static_pixels_and_refuses_animation() {
        let mut bytes = fixture();
        let encoded = STANDARD.encode(&bytes);
        assert_eq!(dimensions(&encoded), Some((1, 1)));
        assert_eq!(decode(&encoded).unwrap().into_raw(), [100, 50, 128, 128]);
        assert!(decode(&STANDARD.encode(&bytes[..33])).is_none());
        // Insert an acTL chunk declaring one frame just after IHDR.
        bytes.splice(33..33, *b"\0\0\0\x08acTL\0\0\0\x01\0\0\0\0\xb4\x2d\xe9\xa0");
        assert!(decode(&STANDARD.encode(bytes)).is_none());
    }

    #[test]
    fn capture_textures_keep_only_the_active_pair_by_identity() {
        let mut cache = CaptureTextures::default();
        let a: Arc<str> = "same bytes".into();
        let b: Arc<str> = "same bytes".into();
        cache.sync(Some(&a), Some(&a));
        assert_eq!(cache.entries.len(), 1);
        cache.sync(Some(&a), Some(&b));
        assert_eq!(cache.entries.len(), 2);
        cache.sync(Some(&b), None);
        assert_eq!(Arc::strong_count(&a), 1);
        cache.stop();
        assert_eq!(Arc::strong_count(&b), 1);
    }
}
