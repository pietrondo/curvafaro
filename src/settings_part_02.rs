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
    /// Also returns the opaque bounding box `(x0, y0, x1, y1)` exclusive.
    pub fn render_argb_overlay_cached(
        &mut self,
        hud: &RuntimeHudInfo,
    ) -> Option<(&[u32], u32, u32, (usize, usize, usize, usize))> {
        if !self.open && !self.config.show_fps {
            return None;
        }
        let key = self.overlay_cache_key(hud);
        let needs_redraw = self.overlay_cache.as_ref().is_none_or(|(k, _, _)| *k != key);
        if needs_redraw {
            let (buf, w, h) = self.render_argb_overlay(hud)?;
            let bounds = overlay_bounds(&buf, w as usize, h as usize);
            self.overlay_cache = Some((key, buf, bounds));
        }
        self.overlay_cache
            .as_ref()
            .map(|(_, buf, bounds)| (buf.as_slice(), 640, 480, *bounds))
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

}
