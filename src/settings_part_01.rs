use std::path::{Path, PathBuf};

use crate::canvas::Canvas;
use crate::font::glyph;
use crate::gpu::{AspectMode, GpuInfo, PresentConfig, UpscalerMode};

const PANEL: u32 = 0xE615_1C26;
const HEADER_BG: u32 = 0xF00E_1620;
const WHITE: u32 = 0xFF_E8EE_F8;
const DIM: u32 = 0xFF_8A94_A6;
const ACCENT: u32 = 0xFF_FBC4_33;
const SELECTED: u32 = 0xF024_384D;
const HUD_BG: u32 = 0xC80E_1620;

const PAGES: [&str; 4] = ["GRAPHICS", "AUDIO", "CONTROLS", "GENERAL"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererMode {
    GpuD3D11,
    CpuSoftware,
}

impl RendererMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::GpuD3D11 => "GPU (D3D11 HARDWARE)",
            Self::CpuSoftware => "CPU SOFTWARE",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::GpuD3D11 => "gpu",
            Self::CpuSoftware => "cpu",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gpu" | "d3d11" | "hardware" => Some(Self::GpuD3D11),
            "cpu" | "software" => Some(Self::CpuSoftware),
            _ => None,
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::GpuD3D11 => Self::CpuSoftware,
            Self::CpuSoftware => Self::GpuD3D11,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InternalScale {
    X1,
    X2,
    X3,
    X4,
    Uhd4K,
}

impl InternalScale {
    const ALL: [Self; 5] = [Self::X1, Self::X2, Self::X3, Self::X4, Self::Uhd4K];

    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::X1 => (640, 480),
            Self::X2 => (1280, 960),
            Self::X3 => (1920, 1440),
            Self::X4 => (2560, 1920),
            Self::Uhd4K => (3840, 2160),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::X1 => "1X (640X480)",
            Self::X2 => "2X (1280X960)",
            Self::X3 => "3X (1920X1440)",
            Self::X4 => "4X (2560X1920)",
            Self::Uhd4K => "4K (3840X2160)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::X1 => "1X",
            Self::X2 => "2X",
            Self::X3 => "3X",
            Self::X4 => "4X",
            Self::Uhd4K => "4K",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::X1 => "1x",
            Self::X2 => "2x",
            Self::X3 => "3x",
            Self::X4 => "4x",
            Self::Uhd4K => "4k",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "1x" | "640x480" => Some(Self::X1),
            "2x" | "1280x960" | "hd" => Some(Self::X2),
            "3x" | "1920x1440" | "1080p" => Some(Self::X3),
            "4x" | "2560x1920" | "1440p" => Some(Self::X4),
            "4k" | "uhd" | "3840x2160" => Some(Self::Uhd4K),
            _ => None,
        }
    }

    pub fn step(self, delta: isize) -> Self {
        let idx = Self::ALL.iter().position(|&v| v == self).unwrap_or(1) as isize;
        let next = (idx + delta).rem_euclid(Self::ALL.len() as isize) as usize;
        Self::ALL[next]
    }
}

pub fn upscaler_label(mode: UpscalerMode) -> &'static str {
    match mode {
        UpscalerMode::FsrRcas => "FSR / RCAS",
        UpscalerMode::NisSharpen => "NIS SHARPEN",
        UpscalerMode::Bicubic => "BICUBIC",
        UpscalerMode::Bilinear => "BILINEAR",
        UpscalerMode::Nearest => "NEAREST",
        UpscalerMode::DlssAuto => "DLSS (AUTO -> FSR)",
        UpscalerMode::Lanczos3 => "LANCZOS3",
        UpscalerMode::CrtScanline => "CRT SCANLINE",
        UpscalerMode::Xbrz => "XBRZ SMOOTH",
    }
}

pub fn upscaler_str(mode: UpscalerMode) -> &'static str {
    match mode {
        UpscalerMode::FsrRcas => "fsr",
        UpscalerMode::NisSharpen => "nis",
        UpscalerMode::Bicubic => "bicubic",
        UpscalerMode::Bilinear => "bilinear",
        UpscalerMode::Nearest => "nearest",
        UpscalerMode::DlssAuto => "dlss",
        UpscalerMode::Lanczos3 => "lanczos3",
        UpscalerMode::CrtScanline => "crt",
        UpscalerMode::Xbrz => "xbrz",
    }
}

pub fn parse_upscaler(s: &str) -> Option<UpscalerMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "fsr" | "rcas" | "fsr_rcas" => Some(UpscalerMode::FsrRcas),
        "nis" | "nis_sharpen" => Some(UpscalerMode::NisSharpen),
        "bicubic" => Some(UpscalerMode::Bicubic),
        "bilinear" => Some(UpscalerMode::Bilinear),
        "nearest" | "integer" => Some(UpscalerMode::Nearest),
        "dlss" | "dlss_auto" => Some(UpscalerMode::DlssAuto),
        "lanczos" | "lanczos3" => Some(UpscalerMode::Lanczos3),
        "crt" | "scanline" | "crt_scanline" => Some(UpscalerMode::CrtScanline),
        "xbrz" | "xbr" => Some(UpscalerMode::Xbrz),
        _ => None,
    }
}

fn step_upscaler(mode: UpscalerMode, delta: isize) -> UpscalerMode {
    const ALL: [UpscalerMode; 9] = [
        UpscalerMode::FsrRcas,
        UpscalerMode::NisSharpen,
        UpscalerMode::Bicubic,
        UpscalerMode::Lanczos3,
        UpscalerMode::Xbrz,
        UpscalerMode::CrtScanline,
        UpscalerMode::Bilinear,
        UpscalerMode::Nearest,
        UpscalerMode::DlssAuto,
    ];
    let idx = ALL.iter().position(|&v| v == mode).unwrap_or(0) as isize;
    ALL[(idx + delta).rem_euclid(ALL.len() as isize) as usize]
}

pub fn aspect_label(mode: AspectMode) -> &'static str {
    match mode {
        AspectMode::Ratio4x3 => "4:3 (ORIGINAL)",
        AspectMode::Ratio16x9 => "16:9 (ZOOM/CROP)",
        AspectMode::Stretch => "STRETCH",
    }
}

pub fn aspect_str(mode: AspectMode) -> &'static str {
    match mode {
        AspectMode::Ratio4x3 => "4:3",
        AspectMode::Ratio16x9 => "16:9",
        AspectMode::Stretch => "stretch",
    }
}

pub fn parse_aspect(s: &str) -> Option<AspectMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "4:3" | "4x3" | "original" => Some(AspectMode::Ratio4x3),
        "16:9" | "16x9" | "wide" => Some(AspectMode::Ratio16x9),
        "stretch" | "fill" => Some(AspectMode::Stretch),
        _ => None,
    }
}

fn step_aspect(mode: AspectMode, delta: isize) -> AspectMode {
    const ALL: [AspectMode; 3] = [AspectMode::Ratio4x3, AspectMode::Ratio16x9, AspectMode::Stretch];
    let idx = ALL.iter().position(|&v| v == mode).unwrap_or(0) as isize;
    ALL[(idx + delta).rem_euclid(ALL.len() as isize) as usize]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSettings {
    pub renderer: RendererMode,
    pub internal_scale: InternalScale,
    pub upscaler: UpscalerMode,
    pub sharpness: u8,
    pub aspect: AspectMode,
    pub vsync: bool,
    pub fullscreen: bool,
    pub aniso_16x: bool,
    pub fxaa: bool,
    pub msaa_samples: u32,
    pub cinematic_fx: bool,
    pub master_volume: u8,
    pub mute: bool,
    pub gamepad_enabled: bool,
    pub deadzone_pct: u8,
    pub show_fps: bool,
    pub frame_limit_60: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        let mut s = Self {
            renderer: if cfg!(windows) {
                RendererMode::GpuD3D11
            } else {
                RendererMode::CpuSoftware
            },
            internal_scale: InternalScale::X2,
            upscaler: UpscalerMode::FsrRcas,
            sharpness: 60,
            aspect: AspectMode::Ratio4x3,
            vsync: true,
            fullscreen: false,
            aniso_16x: true,
            fxaa: false,
            msaa_samples: 1,
            cinematic_fx: true,
            master_volume: 80,
            mute: false,
            gamepad_enabled: true,
            deadzone_pct: 15,
            show_fps: true,
            frame_limit_60: true,
        };
        s.apply_env_overrides();
        s
    }
}

impl GameSettings {
    pub fn apply_env_overrides(&mut self) {
        if let Ok(v) = std::env::var("SEGAGT_RENDERER") {
            if let Some(m) = RendererMode::parse(&v) {
                self.renderer = m;
            }
        }
        if let Ok(v) = std::env::var("SEGAGT_INTERNAL_SCALE") {
            if let Some(sc) = InternalScale::parse(&v) {
                self.internal_scale = sc;
            }
        }
        if let Ok(v) = std::env::var("SEGAGT_UPSCALER") {
            if let Some(u) = parse_upscaler(&v) {
                self.upscaler = u;
            }
        }
        if let Ok(v) = std::env::var("SEGAGT_SCREEN_MODE") {
            if v.trim().eq_ignore_ascii_case("fullscreen") {
                self.fullscreen = true;
            } else if v.trim().eq_ignore_ascii_case("windowed") {
                self.fullscreen = false;
            }
        }
        if let Ok(v) = std::env::var("SEGAGT_ANISO_16X") {
            self.aniso_16x = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Ok(v) = std::env::var("SEGAGT_FXAA") {
            self.fxaa = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Ok(v) = std::env::var("SEGAGT_MSAA") {
            if let Ok(n) = v.trim().parse::<u32>() {
                self.msaa_samples = match n {
                    4.. => 4,
                    2 | 3 => 2,
                    _ => 1,
                };
            }
        }
        if let Ok(v) = std::env::var("SEGAGT_CINEMATIC_FX") {
            self.cinematic_fx = v == "1" || v.eq_ignore_ascii_case("true");
        }
    }

    pub fn present_config(&self) -> PresentConfig {
        let (internal_w, internal_h) = self.internal_scale.dimensions();
        PresentConfig {
            internal_w,
            internal_h,
            upscaler: self.upscaler,
            sharpness: self.sharpness as f32 / 100.0,
            aspect: self.aspect,
            vsync: self.vsync,
            aniso_16x: self.aniso_16x,
            fxaa: self.fxaa,
            msaa_samples: self.msaa_samples,
            cinematic_fx: self.cinematic_fx,
        }
    }

    pub fn parse_toml(text: &str) -> (Self, usize) {
        let mut s = Self::default();
        let mut last_page = 0usize;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, raw_v)) = line.split_once('=') else {
                continue;
            };
            let v = raw_v.trim().trim_matches('"');
            match k.trim() {
                "last_page" => {
                    if let Ok(p) = v.parse::<usize>() {
                        if p < PAGES.len() {
                            last_page = p;
                        }
                    }
                }
                "renderer" => {
                    if let Some(m) = RendererMode::parse(v) {
                        s.renderer = m;
                    }
                }
                "internal_scale" => {
                    if let Some(sc) = InternalScale::parse(v) {
                        s.internal_scale = sc;
                    }
                }
                "upscaler" => {
                    if let Some(u) = parse_upscaler(v) {
                        s.upscaler = u;
                    }
                }
                "sharpness" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.sharpness = (n / 10 * 10).min(100);
                    }
                }
                "aspect" => {
                    if let Some(a) = parse_aspect(v) {
                        s.aspect = a;
                    }
                }
                "vsync" => s.vsync = v.eq_ignore_ascii_case("true"),
                "fullscreen" => s.fullscreen = v.eq_ignore_ascii_case("true"),
                "aniso_16x" => s.aniso_16x = v.eq_ignore_ascii_case("true"),
                "fxaa" => s.fxaa = v.eq_ignore_ascii_case("true"),
                "cinematic_fx" => s.cinematic_fx = v.eq_ignore_ascii_case("true"),
                "msaa_samples" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.msaa_samples = match n {
                            4.. => 4,
                            2 | 3 => 2,
                            _ => 1,
                        };
                    }
                }
                "master_volume" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.master_volume = (n / 10 * 10).min(100);
                    }
                }
                "mute" => s.mute = v.eq_ignore_ascii_case("true"),
                "gamepad_enabled" => s.gamepad_enabled = v.eq_ignore_ascii_case("true"),
                "deadzone_pct" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.deadzone_pct = n.clamp(5, 30);
                    }
                }
                "show_fps" => s.show_fps = v.eq_ignore_ascii_case("true"),
                "frame_limit_60" => s.frame_limit_60 = v.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
        (s, last_page)
    }

    pub fn to_toml(&self, last_page: usize) -> String {
        format!(
            "# Curvafaro in-game settings (F9)\n\
             last_page = {last_page}\n\
             renderer = \"{}\"\n\
             internal_scale = \"{}\"\n\
             upscaler = \"{}\"\n\
             sharpness = {}\n\
             aspect = \"{}\"\n\
             vsync = {}\n\
             fullscreen = {}\n\
             aniso_16x = {}\n\
             fxaa = {}\n\
             msaa_samples = {}\n\
             cinematic_fx = {}\n\
             master_volume = {}\n\
             mute = {}\n\
             gamepad_enabled = {}\n\
             deadzone_pct = {}\n\
             show_fps = {}\n\
             frame_limit_60 = {}\n",
            self.renderer.as_str(),
            self.internal_scale.as_str(),
            upscaler_str(self.upscaler),
            self.sharpness,
            aspect_str(self.aspect),
            self.vsync,
            self.fullscreen,
            self.aniso_16x,
            self.fxaa,
            self.msaa_samples,
            self.cinematic_fx,
            self.master_volume,
            self.mute,
            self.gamepad_enabled,
            self.deadzone_pct,
            self.show_fps,
            self.frame_limit_60,
        )
    }
}

/// Live runtime metrics shown inside the F9 overlay & optional FPS HUD.
#[derive(Clone, Debug, Default)]
pub struct RuntimeHudInfo {
    pub fps: f64,
    pub tris: u32,
    pub vmu_reads: u64,
    pub vmu_writes: u64,
    pub gpu_active: bool,
    pub gpu_info: Option<GpuInfo>,
}

pub struct SettingsOverlay {
    open: bool,
    pause_mode: bool,
    pause_row: usize,
    quit_requested: bool,
    page: usize,
    row: usize,
    revision: u64,
    previous_keys: [bool; 7],
    settings_path: PathBuf,
    save_error: bool,
    overlay_cache: Option<(u64, Vec<u32>, (usize, usize, usize, usize))>,
    pub config: GameSettings,
}

