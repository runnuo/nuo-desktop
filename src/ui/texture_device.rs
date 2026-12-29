//! Window-owned texture uploads shared by the capture and catalog caches.
use optics_app::{
    Frame, StartHost,
    gfx::{Device, Format, Image, sys},
    ui::sys::optics_ui,
};

pub(super) struct TextureDevice {
    device: Device,
    ui: *mut optics_ui,
}

impl TextureDevice {
    pub(super) fn acquire(host: &mut StartHost) -> Option<Self> {
        let ui = host.ui().as_raw();
        let device = host.try_optics_gfx_device()?;
        // SAFETY: the start hook supplies a live device. Retain our own reference
        // for later uploads, with one matching release in Drop. The Rust view
        // returned by borrow_raw does not release this reference itself.
        #[allow(unsafe_code)]
        let device = unsafe { Device::borrow_raw(sys::optics_gfx_device_retain(device.as_raw())) };
        Some(Self { device, ui })
    }

    pub(super) fn upload(&self, width: u32, height: u32, rgba: &[u8]) -> Option<Image> {
        Image::from_bytes(&self.device, width, height, Format::Rgba8Unorm, rgba).ok()
    }

    pub(super) fn paint(
        &self,
        f: &mut Frame<'_>,
        image: &Image,
        width: f32,
        height: f32,
        radius: f32,
    ) -> bool {
        self.paint_fit(
            f,
            image,
            width,
            height,
            radius,
            optics_app::ui::ImageFit::Fill,
        )
    }

    pub(super) fn paint_fit(
        &self,
        f: &mut Frame<'_>,
        image: &Image,
        width: f32,
        height: f32,
        radius: f32,
        fit: optics_app::ui::ImageFit,
    ) -> bool {
        if self.ui != f.as_raw()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.
            || height <= 0.
        {
            return false;
        }
        f.picture(image)
            .size(width, height)
            .fit(fit)
            .corner_radius(radius)
            .show();
        true
    }
}

impl Drop for TextureDevice {
    fn drop(&mut self) {
        // SAFETY: acquire retained exactly one reference and this handle cannot clone.
        #[allow(unsafe_code)]
        unsafe {
            sys::optics_gfx_device_release(self.device.as_raw());
        }
    }
}
