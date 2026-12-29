//! Runtime textures for extension-owned artwork, indexed by catalog package ID.
use super::texture_device::TextureDevice;
use optics_app::ui::Frame;

/// The device belongs to the active window. Release its textures in the stop hook.
#[derive(Default)]
pub(crate) struct ListingImages {
    catalog: Option<String>,
    images: std::collections::HashMap<String, optics_app::gfx::Image>,
    device: Option<TextureDevice>,
}

impl ListingImages {
    pub(crate) fn start(&mut self, host: &mut optics_app::StartHost) {
        self.stop();
        self.device = TextureDevice::acquire(host);
    }

    pub(crate) fn stop(&mut self) {
        *self = Self::default();
    }

    pub(super) fn sync(&mut self, artwork: Option<&crate::backend::catalog::artwork::Artwork>) {
        use crate::backend::catalog::artwork::EDGE;
        if self.catalog.as_deref() == artwork.map(|art| art.catalog_sha256.as_str()) {
            return;
        }
        self.images.clear();
        self.catalog = artwork.map(|art| art.catalog_sha256.clone());
        let (Some(art), Some(device)) = (artwork, &self.device) else {
            return;
        };
        for (id, pixels) in &art.pixels {
            if let Some(image) = device.upload(EDGE, EDGE, pixels) {
                self.images.insert(id.clone(), image);
            }
        }
    }

    pub(super) fn paint(&self, f: &mut Frame<'_>, id: &str, size: f32) -> bool {
        let Some(image) = self.images.get(id) else {
            return false;
        };
        self.device
            .as_ref()
            .is_some_and(|device| device.paint(f, image, size, size, size * 0.18))
    }
}
