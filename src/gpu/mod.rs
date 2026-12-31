//! Hardware GPU 3D PVR2 renderer & upscaling pipeline (`pietr-uuew.9`).
//!
//! On Windows uses Direct3D 11 (`d3d11.dll`, `dxgi.dll`, `d3dcompiler_47.dll`)
//! via zero-dependency Win32 COM FFI so local offline AOT builds keep zero
//! external crates while delivering real hardware 3D rendering (NVIDIA GeForce,
//! AMD Radeon, Intel) at up to 4K internal resolution with FSR/RCAS, NIS,
//! Bicubic, Bilinear, and Nearest GPU upscaling shaders plus dynamic NVIDIA
//! DLSS (`sl.interposer.dll`) runtime detection.

#[cfg(windows)]
mod d3d11;
#[cfg(target_os = "linux")]
mod glx;
pub mod motion;
#[cfg(not(any(windows, target_os = "linux")))]
mod stub;

use crate::dc::pvr2_ta::TaScene;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpscalerMode {
    FsrRcas = 0,
    NisSharpen = 1,
    Bicubic = 2,
    Bilinear = 3,
    Nearest = 4,
    DlssAuto = 5,
    Lanczos3 = 6,
    CrtScanline = 7,
    Xbrz = 8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AspectMode {
    Ratio4x3,
    Ratio16x9,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DlssStatus {
    Available,
    UnavailableNoRuntime,
    UnavailableNonNvidia,
}

impl DlssStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Available => "AVAILABLE (STREAMLINE)",
            Self::UnavailableNoRuntime => "N/A (NO SL.INTERPOSER -> FSR)",
            Self::UnavailableNonNvidia => "N/A (NON-NVIDIA -> FSR)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct GpuInfo {
    pub backend: &'static str,
    pub adapter_name: String,
    pub vram_mb: u32,
    pub is_nvidia: bool,
    pub dlss: DlssStatus,
}

#[derive(Clone, Copy, Debug)]
pub struct PresentConfig {
    pub internal_w: u32,
    pub internal_h: u32,
    pub upscaler: UpscalerMode,
    pub sharpness: f32,
    pub aspect: AspectMode,
    pub vsync: bool,
    pub aniso_16x: bool,
    pub fxaa: bool,
    pub msaa_samples: u32,
    pub cinematic_fx: bool,
}

impl Default for PresentConfig {
    fn default() -> Self {
        Self {
            internal_w: 1280,
            internal_h: 960,
            upscaler: UpscalerMode::FsrRcas,
            sharpness: 0.6,
            aspect: AspectMode::Ratio4x3,
            vsync: true,
            aniso_16x: true,
            fxaa: false,
            msaa_samples: 1,
            cinematic_fx: false,
        }
    }
}

/// Optional ARGB (`0xAARRGGBB`) overlay layer composited on top of the upscaled frame.
pub struct OverlayLayer<'a> {
    pub pixels: &'a [u32],
    pub width: u32,
    pub height: u32,
}

#[cfg(windows)]
pub use d3d11::GpuRenderer;
#[cfg(target_os = "linux")]
pub use glx::GpuRenderer;
#[cfg(not(any(windows, target_os = "linux")))]
pub use stub::GpuRenderer;

/// Computes aspect-preserving viewport `(x, y, w, h)` inside `(win_w, win_h)`.
pub fn compute_viewport(win_w: u32, win_h: u32, aspect: AspectMode) -> (f32, f32, f32, f32) {
    let ww = win_w.max(1) as f32;
    let wh = win_h.max(1) as f32;
    let target_ratio = match aspect {
        AspectMode::Ratio4x3 => 4.0 / 3.0,
        AspectMode::Ratio16x9 => 16.0 / 9.0,
        AspectMode::Stretch => return (0.0, 0.0, ww, wh),
    };
    let win_ratio = ww / wh;
    if win_ratio > target_ratio {
        let dst_w = (wh * target_ratio).round();
        let dst_x = ((ww - dst_w) * 0.5).floor();
        (dst_x, 0.0, dst_w, wh)
    } else {
        let dst_h = (ww / target_ratio).round();
        let dst_y = ((wh - dst_h) * 0.5).floor();
        (0.0, dst_y, ww, dst_h)
    }
}

/// Helper trait implemented by the active platform `GpuRenderer`.
pub trait GpuBackend {
    fn info(&self) -> &GpuInfo;
    fn present_scene(
        &mut self,
        scene: &TaScene,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String>;
    fn present_framebuffer(
        &mut self,
        pixels: &[u32],
        src_w: u32,
        src_h: u32,
        cfg: &PresentConfig,
        overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_viewport_preserves_4x3_and_16x9_and_stretch() {
        assert_eq!(compute_viewport(1920, 1080, AspectMode::Ratio4x3), (240.0, 0.0, 1440.0, 1080.0));
        assert_eq!(compute_viewport(1920, 1080, AspectMode::Ratio16x9), (0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(compute_viewport(1000, 1000, AspectMode::Stretch), (0.0, 0.0, 1000.0, 1000.0));
    }
}
