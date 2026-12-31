//! Interactive F9 in-game settings overlay & persistent graphics/audio/controls config (`pietr-uuew.8`).
//!
//! Opens/closes on `F9` (pausing guest execution and clearing Maple input while open),
//! persists settings immediately to `{data}/game-settings.toml`, and renders either
//! onto a semi-transparent ARGB buffer for Direct3D 11 GPU compositing or directly
//! onto the software `Canvas`.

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
    overlay_cache: Option<(u64, Vec<u32>)>,
    pub config: GameSettings,
}

impl SettingsOverlay {
    pub fn load(data_dir: &Path) -> Self {
        let settings_path = data_dir.join("game-settings.toml");
        let (mut config, page) = std::fs::read_to_string(&settings_path)
            .ok()
            .map(|text| GameSettings::parse_toml(&text))
            .unwrap_or_else(|| (GameSettings::default(), 0));
        if std::env::var("SEGAGT_ENV_OVERRIDE").ok().as_deref() == Some("1") {
            config.apply_env_overrides();
        }
        Self {
            open: false,
            pause_mode: false,
            pause_row: 0,
            quit_requested: false,
            page,
            row: 0,
            revision: 0,
            previous_keys: [false; 7],
            settings_path,
            save_error: false,
            overlay_cache: None,
            config,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn take_quit_requested(&mut self) -> bool {
        std::mem::take(&mut self.quit_requested)
    }

    fn row_count(&self) -> usize {
        // Row 0 = section switcher, 1..=N = page items, N+1 = RESUME GAME
        match self.page {
            0 => 1 + 13 + 1, // GRAPHICS: 11 editable + 2 status
            1 => 1 + 3 + 1,  // AUDIO: 2 editable + 1 status
            2 => 1 + 6 + 1,  // CONTROLS: 2 editable + 4 legend
            _ => 1 + 4 + 1,  // GENERAL: 2 editable + 1 VMU status + 1 reset
        }
    }

    /// Polls `[F9, Esc, Left, Right, Up, Down, Enter]` once per host frame.
    pub fn update(&mut self, down: [bool; 7]) -> bool {
        let pressed: [bool; 7] = std::array::from_fn(|i| down[i] && !self.previous_keys[i]);
        self.previous_keys = down;

        if pressed[0] {
            if self.open && self.pause_mode {
                self.pause_mode = false;
            } else {
                self.open = !self.open;
                self.pause_mode = false;
            }
            self.revision = self.revision.wrapping_add(1);
            return self.open;
        }
        if !self.open {
            if pressed[1] {
                self.open = true;
                self.pause_mode = true;
                self.pause_row = 0;
                self.revision = self.revision.wrapping_add(1);
            }
            return self.open;
        }
        if pressed[1] {
            self.open = false;
            self.pause_mode = false;
            self.revision = self.revision.wrapping_add(1);
            return false;
        }
        if self.pause_mode {
            const PAUSE_ITEMS: usize = 3; // Resume, Settings, Quit
            if pressed[4] {
                self.pause_row = (self.pause_row + PAUSE_ITEMS - 1) % PAUSE_ITEMS;
                self.revision = self.revision.wrapping_add(1);
            } else if pressed[5] {
                self.pause_row = (self.pause_row + 1) % PAUSE_ITEMS;
                self.revision = self.revision.wrapping_add(1);
            } else if pressed[6] {
                self.revision = self.revision.wrapping_add(1);
                match self.pause_row {
                    0 => {
                        self.open = false;
                        self.pause_mode = false;
                    }
                    1 => {
                        self.pause_mode = false;
                    }
                    _ => {
                        self.quit_requested = true;
                    }
                }
            }
            return self.open;
        }

        let count = self.row_count();
        if pressed[4] {
            self.row = (self.row + count - 1) % count;
        } else if pressed[5] {
            self.row = (self.row + 1) % count;
        }

        let delta: isize = if pressed[2] {
            -1
        } else if pressed[3] || pressed[6] {
            1
        } else {
            0
        };
        if delta != 0 {
            self.revision = self.revision.wrapping_add(1);
            if self.row == 0 {
                self.page = ((self.page as isize + delta).rem_euclid(PAGES.len() as isize)) as usize;
                self.save();
            } else if self.row == count - 1 {
                if pressed[6] {
                    self.open = false;
                }
            } else if self.apply_item_action(self.row - 1, delta, pressed[6]) {
                self.save();
            }
        }
        self.open
    }

    fn apply_item_action(&mut self, item: usize, delta: isize, enter: bool) -> bool {
        match (self.page, item) {
            // GRAPHICS
            (0, 0) => {
                self.config.renderer = self.config.renderer.toggle();
                true
            }
            (0, 1) => {
                self.config.internal_scale = self.config.internal_scale.step(delta);
                true
            }
            (0, 2) => {
                self.config.upscaler = step_upscaler(self.config.upscaler, delta);
                true
            }
            (0, 3) => {
                let next = (self.config.sharpness as isize + delta * 10).clamp(0, 100) as u8;
                self.config.sharpness = next;
                true
            }
            (0, 4) => {
                self.config.aspect = step_aspect(self.config.aspect, delta);
                true
            }
            (0, 5) => {
                self.config.vsync = !self.config.vsync;
                true
            }
            (0, 6) => {
                self.config.fullscreen = !self.config.fullscreen;
                true
            }
            (0, 7) => {
                self.config.aniso_16x = !self.config.aniso_16x;
                true
            }
            (0, 8) => {
                self.config.fxaa = !self.config.fxaa;
                true
            }
            (0, 9) => {
                self.config.msaa_samples = match (self.config.msaa_samples, delta >= 0) {
                    (1, true) => 2,
                    (2, true) => 4,
                    (4, true) => 1,
                    (1, false) => 4,
                    (2, false) => 1,
                    _ => 2,
                };
                true
            }
            (0, 10) => {
                self.config.cinematic_fx = !self.config.cinematic_fx;
                true
            }
            // AUDIO
            (1, 0) => {
                let next = (self.config.master_volume as isize + delta * 10).clamp(0, 100) as u8;
                self.config.master_volume = next;
                true
            }
            (1, 1) => {
                self.config.mute = !self.config.mute;
                true
            }
            // CONTROLS
            (2, 0) => {
                self.config.gamepad_enabled = !self.config.gamepad_enabled;
                true
            }
            (2, 1) => {
                let next = (self.config.deadzone_pct as isize + delta * 5).clamp(5, 30) as u8;
                self.config.deadzone_pct = next;
                true
            }
            // GENERAL
            (3, 0) => {
                self.config.show_fps = !self.config.show_fps;
                true
            }
            (3, 1) => {
                self.config.frame_limit_60 = !self.config.frame_limit_60;
                true
            }
            (3, 3) if enter => {
                self.config = GameSettings::default();
                true
            }
            _ => false,
        }
    }

    fn save(&mut self) {
        if let Some(parent) = self.settings_path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                eprintln!("could not create in-game settings directory: {error}");
                self.save_error = true;
                return;
            }
        }
        let body = self.config.to_toml(self.page);
        let tmp = self.settings_path.with_extension("toml.tmp");
        let result = std::fs::write(&tmp, body).and_then(|()| {
            std::fs::rename(&tmp, &self.settings_path).map_err(|error| {
                let _ = std::fs::remove_file(&tmp);
                error
            })
        });
        if let Err(error) = result {
            eprintln!("could not save in-game settings: {error}");
            self.save_error = true;
        } else {
            self.save_error = false;
        }
    }

    fn build_page_lines(&self, hud: &RuntimeHudInfo) -> Vec<String> {
        match self.page {
            0 => {
                let adapter = hud
                    .gpu_info
                    .as_ref()
                    .map(|g| format!("{} ({} MB)", g.adapter_name, g.vram_mb))
                    .unwrap_or_else(|| "NONE".to_owned());
                let dlss = hud
                    .gpu_info
                    .as_ref()
                    .map(|g| g.dlss.label())
                    .unwrap_or("UNAVAILABLE");
                vec![
                    format!("RENDERER:     < {} >", self.config.renderer.label()),
                    format!("INTERNAL RES: < {} >", self.config.internal_scale.label()),
                    format!("UPSCALING:    < {} >", upscaler_label(self.config.upscaler)),
                    format!("SHARPNESS:    < {}% >", self.config.sharpness),
                    format!("ASPECT RATIO: < {} >", aspect_label(self.config.aspect)),
                    format!("VSYNC:        < {} >", if self.config.vsync { "ON" } else { "OFF" }),
                    format!(
                        "DISPLAY MODE: < {} >",
                        if self.config.fullscreen { "FULLSCREEN" } else { "WINDOWED" }
                    ),
                    format!(
                        "ANISOTROPIC:  < {} >",
                        if self.config.aniso_16x { "16X" } else { "OFF" }
                    ),
                    format!(
                        "FXAA:         < {} >",
                        if self.config.fxaa { "ON" } else { "OFF" }
                    ),
                    format!(
                        "MSAA:         < {} >",
                        match self.config.msaa_samples {
                            4 => "4X",
                            2 => "2X",
                            _ => "OFF",
                        }
                    ),
                    format!(
                        "CINEMATIC FX: < {} >",
                        if self.config.cinematic_fx { "ON" } else { "OFF" }
                    ),
                    format!("GPU ADAPTER:  {}", adapter.to_ascii_uppercase()),
                    format!("DLSS RUNTIME: {dlss}"),
                ]
            }
            1 => vec![
                format!("MASTER VOLUME: < {}% >", self.config.master_volume),
                format!("MUTE:          < {} >", if self.config.mute { "ON" } else { "OFF" }),
                "AICA ENGINE:   44.1 KHZ STEREO (WAVEOUT)".to_owned(),
            ],
            2 => vec![
                format!(
                    "XINPUT GAMEPAD: < {} >",
                    if self.config.gamepad_enabled { "ON" } else { "OFF" }
                ),
                format!("STICK DEADZONE: < {}% >", self.config.deadzone_pct),
                "KEYS: ARROWS=STEER  ENTER=START  F9=MENU".to_owned(),
                "KEYS: Z/SPACE=A  X=B  A=X  S=Y".to_owned(),
                "KEYS: W/RSHIFT=GAS  Q/LSHIFT=BRAKE".to_owned(),
                "PAD:  L-STICK/DPAD  RT=GAS  LT=BRAKE".to_owned(),
            ],
            _ => vec![
                format!(
                    "FPS / GPU HUD: < {} >",
                    if self.config.show_fps { "ON" } else { "OFF" }
                ),
                format!(
                    "FRAME LIMIT:   < {} >",
                    if self.config.frame_limit_60 { "60 FPS" } else { "UNLIMITED" }
                ),
                format!(
                    "VMU SLOT A1:   VMU_A1.BIN (R:{} W:{})",
                    hud.vmu_reads, hud.vmu_writes
                ),
                "RESET DEFAULTS [PRESS ENTER]".to_owned(),
            ],
        }
    }

    fn overlay_cache_key(&self, hud: &RuntimeHudInfo) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(&mut h, self.open as u64);
        mix(&mut h, self.pause_mode as u64);
        mix(&mut h, self.pause_row as u64);
        mix(&mut h, self.page as u64);
        mix(&mut h, self.row as u64);
        mix(&mut h, self.revision);
        mix(&mut h, self.save_error as u64);
        mix(&mut h, self.config.show_fps as u64);
        mix(&mut h, self.config.internal_scale as u64);
        mix(&mut h, self.config.upscaler as u64);
        mix(&mut h, hud.fps.round() as u64);
        mix(&mut h, hud.tris as u64);
        mix(&mut h, hud.gpu_active as u64);
        if self.open {
            mix(&mut h, hud.vmu_reads);
            mix(&mut h, hud.vmu_writes);
        }
        h
    }

    /// Cached version of [`Self::render_argb_overlay`] that avoids reallocating
    /// and redrawing the 640x480 ARGB buffer on every host frame.
    pub fn render_argb_overlay_cached(&mut self, hud: &RuntimeHudInfo) -> Option<(&[u32], u32, u32)> {
        if !self.open && !self.config.show_fps {
            return None;
        }
        let key = self.overlay_cache_key(hud);
        let needs_redraw = self.overlay_cache.as_ref().is_none_or(|(k, _)| *k != key);
        if needs_redraw {
            let (buf, _, _) = self.render_argb_overlay(hud)?;
            self.overlay_cache = Some((key, buf));
        }
        self.overlay_cache.as_ref().map(|(_, buf)| (buf.as_slice(), 640, 480))
    }

    /// Renders either the full F9 overlay or the compact FPS/GPU HUD into an ARGB (`0xAARRGGBB`) buffer
    /// for alpha-blended Direct3D 11 GPU compositing. Returns `None` when nothing should be drawn.
    pub fn render_argb_overlay(&self, hud: &RuntimeHudInfo) -> Option<(Vec<u32>, u32, u32)> {
        if !self.open && !self.config.show_fps {
            return None;
        }
        let w = 640usize;
        let h = 480usize;
        let mut buf = vec![0u32; w * h];
        if !self.open {
            // Compact top-left live HUD pill.
            let backend = if hud.gpu_active { "GPU D3D11" } else { "CPU SW" };
            let text = format!(
                "{} | {} | {} | {:.0} FPS | {} TRIS",
                backend,
                self.config.internal_scale.short_label(),
                upscaler_label(self.config.upscaler),
                hud.fps,
                hud.tris
            );
            let pill_w = ((text.len() as i32) * 8 + 16).min(620);
            argb_fill(&mut buf, w, h, 8, 8, pill_w, 22, HUD_BG);
            argb_fill(&mut buf, w, h, 8, 8, 3, 22, ACCENT);
            argb_text(&mut buf, w, h, 16, 14, &text, WHITE, 2);
            return Some((buf, w as u32, h as u32));
        }

        // Semi-transparent backdrop.
        buf.fill(0x9800_0000);
        if self.pause_mode {
            let pw = 360i32;
            let ph = 216i32;
            let x = (w as i32 - pw) / 2;
            let y = (h as i32 - ph) / 2;
            argb_fill(&mut buf, w, h, x, y, pw, ph, PANEL);
            argb_fill(&mut buf, w, h, x, y, pw, 44, HEADER_BG);
            argb_fill(&mut buf, w, h, x, y, pw, 4, ACCENT);
            argb_text(&mut buf, w, h, x + 20, y + 14, "PAUSED", ACCENT, 2);
            argb_text(&mut buf, w, h, x + pw - 108, y + 18, "ESC: RESUME", DIM, 1);

            let items = ["RESUME GAME", "SETTINGS (F9)", "QUIT GAME"];
            for (idx, label) in items.iter().enumerate() {
                let ry = y + 66 + idx as i32 * 38;
                let selected = self.pause_row == idx;
                if selected {
                    argb_fill(&mut buf, w, h, x + 18, ry - 6, pw - 36, 30, SELECTED);
                    argb_fill(&mut buf, w, h, x + 18, ry - 6, 4, 30, ACCENT);
                }
                let color = if selected { ACCENT } else { WHITE };
                argb_text(&mut buf, w, h, x + 32, ry + 3, label, color, 2);
            }
            argb_text(
                &mut buf,
                w,
                h,
                x + 20,
                y + ph - 22,
                "UP/DOWN: SELECT   ENTER: CONFIRM",
                DIM,
                1,
            );
            return Some((buf, w as u32, h as u32));
        }

        // Settings panel.
        let x = 22i32;
        let y = 20i32;
        let pw = 596i32;
        let ph = 440i32;
        argb_fill(&mut buf, w, h, x, y, pw, ph, PANEL);
        argb_fill(&mut buf, w, h, x, y, pw, 44, HEADER_BG);
        argb_fill(&mut buf, w, h, x, y, pw, 4, ACCENT);

        argb_text(&mut buf, w, h, x + 14, y + 14, "CURVAFARO SETTINGS (F9)", ACCENT, 2);
        argb_text(&mut buf, w, h, x + pw - 160, y + 18, "F9/ESC: RESUME", DIM, 1);

        // Row 0: Section tab bar
        let tab_y = y + 54;
        let tab_w = (pw - 28) / 4;
        for (i, label) in PAGES.iter().enumerate() {
            let tx = x + 14 + i as i32 * tab_w;
            let active = i == self.page;
            let focused = self.row == 0 && active;
            if active {
                argb_fill(&mut buf, w, h, tx, tab_y, tab_w - 6, 26, if focused { SELECTED } else { HEADER_BG });
                argb_fill(&mut buf, w, h, tx, tab_y + 23, tab_w - 6, 3, ACCENT);
            }
            argb_text(&mut buf, w, h, tx + 10, tab_y + 7, label, if active { WHITE } else { DIM }, 2);
        }

        // Settings rows (dynamically fitted above the Resume button so rows never overlap).
        let lines = self.build_page_lines(hud);
        let resume_idx = lines.len() + 1;
        let resume_y = y + ph - 50;
        let rows_y = tab_y + 34;
        let available_h = (resume_y - 10 - rows_y).max(1);
        let row_h = (available_h / lines.len().max(1) as i32).clamp(18, 28);
        let text_scale = if row_h < 20 { 1 } else { 2 };
        let text_pad_y = ((row_h - 6 * text_scale) / 2).max(1);
        for (idx, line) in lines.iter().enumerate() {
            let ry = rows_y + idx as i32 * row_h;
            let selected = self.row == idx + 1;
            if selected {
                argb_fill(&mut buf, w, h, x + 14, ry, pw - 28, row_h - 2, SELECTED);
                argb_fill(&mut buf, w, h, x + 14, ry, 4, row_h - 2, ACCENT);
            }
            let max_chars = if text_scale == 2 { 68 } else { 110 };
            let clipped = if line.len() > max_chars { &line[..max_chars] } else { line.as_str() };
            argb_text(&mut buf, w, h, x + 24, ry + text_pad_y, clipped, if selected { WHITE } else { DIM }, text_scale);
        }

        // Resume row
        if self.row == resume_idx {
            argb_fill(&mut buf, w, h, x + 14, resume_y - 4, pw - 28, 26, SELECTED);
            argb_fill(&mut buf, w, h, x + 14, resume_y - 4, 4, 26, ACCENT);
        }
        argb_text(
            &mut buf,
            w,
            h,
            x + 24,
            resume_y + 3,
            "RESUME GAME [ENTER]",
            if self.row == resume_idx { ACCENT } else { WHITE },
            2,
        );

        let footer = if self.save_error {
            "SETTINGS SAVE FAILED"
        } else {
            "UP/DOWN: SELECT   LEFT/RIGHT/ENTER: CHANGE   ROW 0: TAB"
        };
        argb_text(
            &mut buf,
            w,
            h,
            x + 14,
            y + ph - 20,
            footer,
            if self.save_error { ACCENT } else { DIM },
            1,
        );
        Some((buf, w as u32, h as u32))
    }

    /// CPU software fallback compositor (blends the same ARGB overlay/HUD onto a `Canvas`).
    pub fn draw_over(
        &mut self,
        canvas: &mut Canvas,
        base: &[u32],
        base_width: i32,
        base_height: i32,
        hud: &RuntimeHudInfo,
    ) {
        if canvas.width <= 0 || canvas.height <= 0 {
            return;
        }
        canvas.blit(base, base_width, base_height, 0, 0);
        let Some((ov, ow, oh)) = self.render_argb_overlay_cached(hud) else {
            return;
        };
        let cw = canvas.width as usize;
        let ch = canvas.height as usize;
        canvas.with_pixels_mut(|dst_pixels| {
            for y in 0..ch {
                let sy = y * oh as usize / ch.max(1);
                for x in 0..cw {
                    let sx = x * ow as usize / cw.max(1);
                    let src = ov[sy * ow as usize + sx];
                    let a = (src >> 24) & 0xFF;
                    if a == 0 {
                        continue;
                    }
                    let dst = dst_pixels[y * cw + x];
                    if a == 255 {
                        dst_pixels[y * cw + x] = src & 0x00FF_FFFF;
                    } else {
                        let ia = 255 - a;
                        let r = (((src >> 16) & 0xFF) * a + ((dst >> 16) & 0xFF) * ia) / 255;
                        let g = (((src >> 8) & 0xFF) * a + ((dst >> 8) & 0xFF) * ia) / 255;
                        let b = ((src & 0xFF) * a + (dst & 0xFF) * ia) / 255;
                        dst_pixels[y * cw + x] = (r << 16) | (g << 8) | b;
                    }
                }
            }
        });
    }
}

fn argb_fill(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32, w: i32, h: i32, col: u32) {
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(bw as i32).max(0) as usize;
    let y1 = (y + h).min(bh as i32).max(0) as usize;
    for yy in y0..y1 {
        let row = yy * bw;
        for xx in x0..x1 {
            buf[row + xx] = col;
        }
    }
}

fn argb_text(buf: &mut [u32], bw: usize, bh: usize, x: i32, y: i32, text: &str, col: u32, scale: i32) {
    let mut cx = x;
    for ch in text.chars() {
        if ch != ' ' {
            if let Some(pattern) = glyph(ch) {
                for (row, line) in pattern.split('/').enumerate() {
                    for (c, bit) in line.chars().enumerate() {
                        if bit == '#' {
                            argb_fill(
                                buf,
                                bw,
                                bh,
                                cx + c as i32 * scale,
                                y + row as i32 * scale,
                                scale,
                                scale,
                                col,
                            );
                        }
                    }
                }
            }
        }
        cx += 4 * scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_settings_toml_round_trip_preserves_all_fields() {
        let orig = GameSettings {
            renderer: RendererMode::CpuSoftware,
            internal_scale: InternalScale::Uhd4K,
            upscaler: UpscalerMode::Lanczos3,
            sharpness: 80,
            aspect: AspectMode::Ratio16x9,
            vsync: false,
            fullscreen: true,
            aniso_16x: false,
            fxaa: true,
            msaa_samples: 4,
            cinematic_fx: false,
            master_volume: 50,
            mute: true,
            gamepad_enabled: false,
            deadzone_pct: 25,
            show_fps: false,
            frame_limit_60: false,
        };
        let text = orig.to_toml(2);
        let (parsed, page) = GameSettings::parse_toml(&text);
        assert_eq!(parsed, orig);
        assert_eq!(page, 2);
    }

    #[test]
    fn settings_overlay_rows_fit_above_resume_on_every_page() {
        let dir = std::env::temp_dir().join("curvafaro-f9-layout-test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut ov = SettingsOverlay::load(&dir);
        let hud = RuntimeHudInfo::default();
        let y = 20i32;
        let ph = 440i32;
        let tab_y = y + 54;
        let rows_y = tab_y + 34;
        let resume_y = y + ph - 50;
        let available_h = (resume_y - 10 - rows_y).max(1);
        for page in 0..PAGES.len() {
            ov.page = page;
            let lines = ov.build_page_lines(&hud);
            let row_h = (available_h / lines.len().max(1) as i32).clamp(18, 28);
            let bottom = rows_y + lines.len() as i32 * row_h;
            assert!(
                bottom <= resume_y - 6,
                "page {page} ({}) overflows into RESUME row: bottom={bottom}, resume_y={resume_y}",
                PAGES[page]
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f9_overlay_toggles_changes_settings_and_persists_to_disk() {
        let dir = std::env::temp_dir().join("curvafaro-f9-settings-test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut ov = SettingsOverlay::load(&dir);
        assert!(!ov.is_open());

        // Press F9 -> opens
        assert!(ov.update([true, false, false, false, false, false, false]));
        assert!(ov.update([false; 7]));

        // Down -> row 1 (Renderer), Down -> row 2 (Internal Res), Right -> steps 2x -> 3x
        ov.update([false, false, false, false, false, true, false]);
        ov.update([false; 7]);
        ov.update([false, false, false, false, false, true, false]);
        ov.update([false; 7]);
        let before = ov.config.internal_scale;
        ov.update([false, false, false, true, false, false, false]);
        ov.update([false; 7]);
        assert_ne!(ov.config.internal_scale, before);

        // Reload from disk and verify persistence
        let reloaded = SettingsOverlay::load(&dir);
        assert_eq!(reloaded.config.internal_scale, ov.config.internal_scale);
        assert!(!dir.join("game-settings.toml.tmp").exists());

        // Render ARGB overlay buffer and verify non-transparent pixels exist
        let hud = RuntimeHudInfo { fps: 60.0, tris: 7023, gpu_active: true, ..Default::default() };
        let (buf, w, h) = ov.render_argb_overlay(&hud).unwrap();
        assert_eq!((w, h), (640, 480));
        assert!(buf.iter().any(|&p| (p >> 24) > 0xE0));

        // Esc closes overlay
        assert!(!ov.update([false, true, false, false, false, false, false]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn esc_opens_pause_modal_and_supports_resume_settings_and_quit() {
        let dir = std::env::temp_dir().join("curvafaro-esc-pause-test");
        let _ = std::fs::remove_dir_all(&dir);
        let mut ov = SettingsOverlay::load(&dir);

        // Esc while playing opens pause mode instead of quitting.
        assert!(ov.update([false, true, false, false, false, false, false]));
        assert!(ov.pause_mode);
        assert!(!ov.take_quit_requested());
        ov.update([false; 7]);

        // Esc again closes pause mode and resumes.
        assert!(!ov.update([false, true, false, false, false, false, false]));
        assert!(!ov.pause_mode);
        ov.update([false; 7]);

        // Esc -> Down -> Enter enters F9 settings mode.
        assert!(ov.update([false, true, false, false, false, false, false]));
        ov.update([false; 7]);
        ov.update([false, false, false, false, false, true, false]);
        ov.update([false; 7]);
        ov.update([false, false, false, false, false, false, true]);
        assert!(ov.is_open());
        assert!(!ov.pause_mode);
        ov.update([false; 7]);

        // Esc closes settings; Esc -> Down -> Down -> Enter requests quit.
        assert!(!ov.update([false, true, false, false, false, false, false]));
        ov.update([false; 7]);
        assert!(ov.update([false, true, false, false, false, false, false]));
        ov.update([false; 7]);
        ov.update([false, false, false, false, false, true, false]);
        ov.update([false; 7]);
        ov.update([false, false, false, false, false, true, false]);
        ov.update([false; 7]);
        ov.update([false, false, false, false, false, false, true]);
        assert!(ov.take_quit_requested());
        assert!(!ov.take_quit_requested());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
