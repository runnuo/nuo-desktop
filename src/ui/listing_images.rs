//! Runtime textures for extension-owned artwork, indexed by catalog package ID.
use optics_app::ui::Frame;

/// The device belongs to the active window. Release its textures in the stop hook.
#[derive(Default)]
pub(crate) struct ListingImages {
    catalog: Option<String>,
    images: std::collections::HashMap<String, optics_app::gfx::Image>,
    device: Option<optics_app::gfx::Device>,
    ui: *mut optics_app::ui::sys::optics_ui,
}

impl ListingImages {
    pub(crate) fn start(&mut self, host: &optics_app::StartHost) {
        self.stop();
        self.ui = host.ui().as_raw();
        self.device = host.try_optics_gfx_device();
    }

    pub(crate) fn stop(&mut self) {
        *self = Self::default();
    }

    pub(super) fn sync(&mut self, artwork: Option<&crate::backend::catalog::artwork::Artwork>) {
        use crate::backend::catalog::artwork::EDGE;
        use optics_app::gfx::{Format, Image};
        if self.catalog.as_deref() == artwork.map(|art| art.catalog_sha256.as_str()) {
            return;
        }
        self.images.clear();
        self.catalog = artwork.map(|art| art.catalog_sha256.clone());
        let (Some(art), Some(device)) = (artwork, &self.device) else {
            return;
        };
        for (id, pixels) in &art.pixels {
            if let Ok(image) = Image::from_bytes(device, EDGE, EDGE, Format::Rgba8Unorm, pixels) {
                self.images.insert(id.clone(), image);
            }
        }
    }

    pub(super) fn paint(&self, f: &mut Frame<'_>, id: &str, size: f32) -> bool {
        let Some(image) = self.images.get(id) else {
            return false;
        };
        if self.ui != f.as_raw() || !size.is_finite() || size <= 0. {
            return false;
        }
        // SAFETY: the image belongs to this frame's device, the cache keeps it
        // alive through this call and the draw list retains its own reference.
        #[allow(unsafe_code)]
        unsafe {
            f.image_rounded(image.as_raw().cast(), size, size, size * 0.18)
        };
        true
    }
}
