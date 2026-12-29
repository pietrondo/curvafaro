//! Non-Windows stub for `GpuRenderer` (gracefully falls back to CPU software path).

use crate::dc::pvr2_ta::TaScene;
use crate::gpu::{DlssStatus, GpuBackend, GpuInfo, OverlayLayer, PresentConfig};

pub struct GpuRenderer {
    info: GpuInfo,
}

impl GpuRenderer {
    pub fn for_hwnd(_hwnd: *mut std::ffi::c_void, _w: u32, _h: u32) -> Result<Self, String> {
        Err("Hardware D3D11 GPU backend is Windows-only; using CPU software fallback.".to_owned())
    }

    pub fn probe_info() -> GpuInfo {
        GpuInfo {
            backend: "CPU SOFTWARE",
            adapter_name: "Software Fallback (Linux/Unix)".to_owned(),
            vram_mb: 0,
            is_nvidia: false,
            dlss: DlssStatus::UnavailableNonNvidia,
        }
    }
}

impl GpuBackend for GpuRenderer {
    fn info(&self) -> &GpuInfo {
        &self.info
    }

    fn present_scene(
        &mut self,
        _scene: &TaScene,
        _cfg: &PresentConfig,
        _overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        Err("GPU backend unavailable on this platform".to_owned())
    }

    fn present_framebuffer(
        &mut self,
        _pixels: &[u32],
        _src_w: u32,
        _src_h: u32,
        _cfg: &PresentConfig,
        _overlay: Option<OverlayLayer<'_>>,
    ) -> Result<(), String> {
        Err("GPU backend unavailable on this platform".to_owned())
    }
}
