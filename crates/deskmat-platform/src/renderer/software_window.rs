//! Slint `MinimalSoftwareWindow` backed by a Wayland `wl_shm` `SlotPool`.

use std::rc::Rc;

use anyhow::{Context, Result};
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::WindowAdapter;
use slint::PhysicalSize;
use smithay_client_toolkit::shm::{slot::SlotPool, Shm};
use wayland_client::protocol::{wl_shm, wl_surface::WlSurface};

/// Convert Slint premultiplied RGBA pixels into native-endian `wl_shm::Format::Argb8888`
/// bytes (`[B, G, R, A]` on little-endian hosts).
pub fn premultiplied_rgba_to_argb8888(pixels: &[PremultipliedRgbaColor], out: &mut [u8]) {
    let (chunks, _) = out.as_chunks_mut::<4>();
    for (px, dst) in pixels.iter().zip(chunks) {
        let word = (u32::from(px.alpha) << 24)
            | (u32::from(px.red) << 16)
            | (u32::from(px.green) << 8)
            | u32::from(px.blue);
        *dst = word.to_ne_bytes();
    }
}

/// Window adapter for Wayland Layer Shell using Slint's CPU software renderer.
pub struct LayerShellSoftwareWindow {
    window: Rc<MinimalSoftwareWindow>,
    pool: SlotPool,
    pixel_buf: Vec<PremultipliedRgbaColor>,
    width: u32,
    height: u32,
}

impl LayerShellSoftwareWindow {
    /// Create a new software-rendered Wayland layer-shell window adapter.
    pub fn new(shm: &Shm, width: u32, height: u32) -> Result<Self> {
        let initial_bytes = (width.max(1) as usize) * (height.max(1) as usize) * 4 * 2;
        let pool = SlotPool::new(initial_bytes, shm)
            .context("Failed to create Wayland wl_shm SlotPool")?;

        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        window.set_size(PhysicalSize::new(width, height));

        Ok(Self {
            window,
            pool,
            pixel_buf: vec![PremultipliedRgbaColor::default(); (width as usize) * (height as usize)],
            width,
            height,
        })
    }

    /// Underlying Slint [`MinimalSoftwareWindow`] adapter.
    pub fn adapter(&self) -> Rc<MinimalSoftwareWindow> {
        Rc::clone(&self.window)
    }

    /// Current physical width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Current physical height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Update the logical/physical surface dimensions when Wayland configures a new size.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == self.width && height == self.height {
            return;
        }
        self.width = width;
        self.height = height;
        self.pixel_buf
            .resize((width as usize) * (height as usize), PremultipliedRgbaColor::default());
        self.window.set_size(PhysicalSize::new(width, height));
        self.window.request_redraw();
    }

    /// Render pending Slint changes into a `wl_shm` buffer and commit to `surface`.
    ///
    /// Returns `Ok(true)` if a new frame was rendered and committed.
    pub fn render_if_needed(&mut self, surface: &WlSurface) -> Result<bool> {
        if self.width == 0 || self.height == 0 {
            return Ok(false);
        }

        let width = self.width;
        let height = self.height;
        let mut rendered = false;

        self.window.draw_if_needed(|renderer| {
            renderer.render(&mut self.pixel_buf, width as usize);
            rendered = true;
        });

        if !rendered {
            return Ok(false);
        }

        let stride = (width as i32) * 4;
        let (buffer, canvas) = self
            .pool
            .create_buffer(
                width as i32,
                height as i32,
                stride,
                wl_shm::Format::Argb8888,
            )
            .context("Failed to allocate wl_shm buffer from SlotPool")?;

        premultiplied_rgba_to_argb8888(&self.pixel_buf, canvas);

        buffer
            .attach_to(surface)
            .context("Failed to attach wl_shm buffer to surface")?;
        surface.damage_buffer(0, 0, width as i32, height as i32);
        surface.commit();

        Ok(true)
    }

    /// Request a full repaint on the next render pass (e.g. after remapping).
    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// Detach the current buffer to hide (unmap) the Wayland surface.
    pub fn unmap(&self, surface: &WlSurface) {
        surface.attach(None, 0, 0);
        surface.commit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_rgba_to_argb8888_packs_native_endian() {
        let pixels = [PremultipliedRgbaColor {
            red: 0x11,
            green: 0x22,
            blue: 0x33,
            alpha: 0x44,
        }];
        let mut out = [0u8; 4];
        premultiplied_rgba_to_argb8888(&pixels, &mut out);
        assert_eq!(out, 0x4411_2233u32.to_ne_bytes());
    }
}
