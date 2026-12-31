fn blend_alpha_channel(src: u32, dst: u32, alpha: u32) -> u32 {
    let inverse = 255 - alpha;
    let value = src * alpha + dst * inverse;
    (value + 1 + (value >> 8)) >> 8
}

fn overlay_bounds(buf: &[u32], w: usize, h: usize) -> (usize, usize, usize, usize) {
    let mut x0 = w;
    let mut y0 = h;
    let mut x1 = 0usize;
    let mut y1 = 0usize;
    for y in 0..h {
        let row = &buf[y * w..(y + 1) * w];
        if let Some(first) = row.iter().position(|&pixel| pixel >> 24 != 0) {
            let last = row.iter().rposition(|&pixel| pixel >> 24 != 0).unwrap_or(first);
            x0 = x0.min(first);
            x1 = x1.max(last + 1);
            y0 = y0.min(y);
            y1 = y1.max(y + 1);
        }
    }
    if x0 >= x1 || y0 >= y1 {
        (0, 0, 0, 0)
    } else {
        (x0, y0, x1, y1)
    }
}

impl SettingsOverlay {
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
        let Some((ov, ow, oh, (bx0, by0, bx1, by1))) = self.render_argb_overlay_cached(hud) else {
            return;
        };
        if bx1 <= bx0 || by1 <= by0 {
            return;
        }
        let cw = canvas.width as usize;
        let ch = canvas.height as usize;
        let x_step = ((ow as u64) << 16) / cw.max(1) as u64;
        let y_step = ((oh as u64) << 16) / ch.max(1) as u64;
        let dx0 = (bx0 * cw) / ow as usize;
        let dx1 = ((bx1 * cw) + ow as usize - 1) / ow as usize;
        let dy0 = (by0 * ch) / oh as usize;
        let dy1 = ((by1 * ch) + oh as usize - 1) / oh as usize;
        let ov_w = ow as usize;
        canvas.with_pixels_mut(|dst_pixels| {
            let mut y_acc = dy0 as u64 * y_step;
            for y in dy0..dy1.min(ch) {
                let sy = (y_acc >> 16) as usize;
                y_acc += y_step;
                if sy < by0 || sy >= by1 {
                    continue;
                }
                let row = sy * ov_w;
                let mut x_acc = dx0 as u64 * x_step;
                for x in dx0..dx1.min(cw) {
                    let sx = (x_acc >> 16) as usize;
                    x_acc += x_step;
                    if sx < bx0 || sx >= bx1 {
                        continue;
                    }
                    let src = ov[row + sx];
                    let a = (src >> 24) & 0xFF;
                    if a == 0 {
                        continue;
                    }
                    let dst = dst_pixels[y * cw + x];
                    if a == 255 {
                        dst_pixels[y * cw + x] = src & 0x00FF_FFFF;
                    } else {
                        let r = blend_alpha_channel((src >> 16) & 0xFF, (dst >> 16) & 0xFF, a);
                        let g = blend_alpha_channel((src >> 8) & 0xFF, (dst >> 8) & 0xFF, a);
                        let b = blend_alpha_channel(src & 0xFF, dst & 0xFF, a);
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
    fn overlay_bounds_finds_only_non_transparent_pixels() {
        let mut buf = vec![0u32; 10 * 8];
        buf[3 * 10 + 2] = 0xFF00_0000;
        buf[5 * 10 + 6] = 0x80FF_FFFF;
        assert_eq!(overlay_bounds(&buf, 10, 8), (2, 3, 7, 6));
        assert_eq!(overlay_bounds(&vec![0u32; 8], 4, 2), (0, 0, 0, 0));
    }

    #[test]
    fn blend_alpha_channel_matches_division_by_255() {
        for alpha in [0u32, 1, 64, 127, 128, 254, 255] {
            for src in [0u32, 17, 128, 255] {
                for dst in [0u32, 42, 128, 255] {
                    let expected = (src * alpha + dst * (255 - alpha)) / 255;
                    assert_eq!(blend_alpha_channel(src, dst, alpha), expected);
                }
            }
        }
    }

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
