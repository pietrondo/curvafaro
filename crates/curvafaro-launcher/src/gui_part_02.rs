impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        apply_theme(ctx);
        self.drain_events();
        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let lang = self.settings.ui_language.clone();

        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(NAVY_PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(logo) = &self.logo {
                        let size = logo.size_vec2();
                        let scale = (84.0 / size.x).min(64.0 / size.y);
                        ui.image((logo.id(), size * scale));
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(t(&lang, "title"))
                                .color(BEAM_GOLD)
                                .size(26.0)
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new(t(&lang, "tagline"))
                                .color(INK_MUTED)
                                .size(13.0),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_label(t(&lang, "language"))
                            .selected_text(if is_italian(&self.settings.ui_language) {
                                "Italiano"
                            } else {
                                "English"
                            })
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(!is_italian(&self.settings.ui_language), "English")
                                    .clicked()
                                {
                                    self.settings.ui_language = "en".to_owned();
                                    self.save_settings();
                                }
                                if ui
                                    .selectable_label(is_italian(&self.settings.ui_language), "Italiano")
                                    .clicked()
                                {
                                    self.settings.ui_language = "it".to_owned();
                                    self.save_settings();
                                }
                            });
                    });
                });
            });

        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(NAVY_PANEL)
                    .inner_margin(egui::Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(format!("Curvafaro v{}", env!("CARGO_PKG_VERSION")))
                        .color(INK_MUTED)
                        .size(11.0),
                );
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(SEA_DARK)
                    .inner_margin(egui::Margin::symmetric(16, 14)),
            )
            .show(ctx, |ui| {
                // Disc selector card.
                card(ui, |ui| {
                    ui.strong(t(&lang, "disc_heading"));
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 110.0).max(160.0);
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.settings.disc_path)
                                .desired_width(width)
                                .hint_text(t(&lang, "disc_hint")),
                        );
                        if edit.lost_focus() {
                            self.save_settings();
                        }
                        if ui.button(t(&lang, "browse")).clicked() {
                            let current_disc = PathBuf::from(self.settings.disc_path.trim());
                            let initial_dir = current_disc
                                .parent()
                                .filter(|path| path.is_dir())
                                .map(Path::to_path_buf)
                                .or_else(|| {
                                    runner::detect_default_disc().and_then(|path| {
                                        path.parent()
                                            .filter(|parent| parent.is_dir())
                                            .map(Path::to_path_buf)
                                    })
                                })
                                .or_else(|| std::env::current_dir().ok())
                                .unwrap_or_else(|| PathBuf::from("."));
                            if let Some(path) = rfd::FileDialog::new()
                                .set_title(t(&lang, "picker_title"))
                                .add_filter("Dreamcast disc images (.nrg, .cdi)", &["nrg", "cdi"])
                                .set_directory(initial_dir)
                                .set_parent(frame)
                                .pick_file()
                            {
                                let supported = path
                                    .extension()
                                    .and_then(|extension| extension.to_str())
                                    .is_some_and(|extension| {
                                        extension.eq_ignore_ascii_case("nrg")
                                            || extension.eq_ignore_ascii_case("cdi")
                                    });
                                if supported {
                                    self.settings.disc_path = path.display().to_string();
                                    self.save_settings();
                                } else {
                                    self.status = "Choose an .nrg or .cdi disc image.".to_owned();
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(t(&lang, "required_files_heading"))
                            .color(BEAM_LIGHT)
                            .size(12.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(t(&lang, "required_files_body"))
                            .color(INK_MUTED)
                            .size(11.5),
                    );
                });

                ui.add_space(10.0);

                // Settings card (all-in-one native x86-64 AOT + F9 in-game menu).
                card(ui, |ui| {
                    ui.strong(t(&lang, "settings_heading"));
                    ui.horizontal_wrapped(|ui| {
                        egui::ComboBox::from_label(t(&lang, "resolution"))
                            .selected_text(&self.settings.game_resolution)
                            .show_ui(ui, |ui| {
                                for res in ["auto", "640x480", "1280x720", "1920x1080"] {
                                    if ui
                                        .selectable_label(self.settings.game_resolution == res, res)
                                        .clicked()
                                    {
                                        self.settings.game_resolution = res.to_owned();
                                        self.save_settings();
                                    }
                                }
                            });

                        egui::ComboBox::from_label(t(&lang, "screen_mode"))
                            .selected_text(if self.settings.screen_mode == "fullscreen" {
                                t(&lang, "fullscreen")
                            } else {
                                t(&lang, "windowed")
                            })
                            .show_ui(ui, |ui| {
                                for (val, key) in [
                                    ("windowed", "windowed"),
                                    ("fullscreen", "fullscreen"),
                                ] {
                                    if ui
                                        .selectable_label(
                                            self.settings.screen_mode == val,
                                            t(&lang, key),
                                        )
                                        .clicked()
                                    {
                                        self.settings.screen_mode = val.to_owned();
                                        self.save_settings();
                                    }
                                }
                            });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let rend_label = if self.settings.renderer == "cpu" {
                            t(&lang, "renderer_cpu")
                        } else {
                            t(&lang, "renderer_gpu")
                        };
                        egui::ComboBox::from_label(t(&lang, "renderer"))
                            .selected_text(rend_label)
                            .show_ui(ui, |ui| {
                                for (val, key) in [("gpu", "renderer_gpu"), ("cpu", "renderer_cpu")]
                                {
                                    if ui
                                        .selectable_label(
                                            self.settings.renderer == val,
                                            t(&lang, key),
                                        )
                                        .clicked()
                                    {
                                        self.settings.renderer = val.to_owned();
                                        self.save_settings();
                                    }
                                }
                            });

                        let scale_label = match self.settings.internal_scale.as_str() {
                            "1x" => "1x (640x480)",
                            "3x" => "3x (1920x1440)",
                            "4x" => "4x (2560x1920)",
                            "4k" => "4K (3840x2160)",
                            _ => "2x (1280x960)",
                        };
                        egui::ComboBox::from_label(t(&lang, "internal_scale"))
                            .selected_text(scale_label)
                            .show_ui(ui, |ui| {
                                for (val, lbl) in [
                                    ("1x", "1x (640x480)"),
                                    ("2x", "2x (1280x960)"),
                                    ("3x", "3x (1920x1440)"),
                                    ("4x", "4x (2560x1920)"),
                                    ("4k", "4K (3840x2160)"),
                                ] {
                                    if ui
                                        .selectable_label(self.settings.internal_scale == val, lbl)
                                        .clicked()
                                    {
                                        self.settings.internal_scale = val.to_owned();
                                        self.save_settings();
                                    }
                                }
                            });

                        let up_label = match self.settings.upscaler.as_str() {
                            "nis" => "NIS Sharpen",
                            "bicubic" => "Bicubic",
                            "lanczos3" => "Lanczos3",
                            "xbrz" => "xBRZ Smooth",
                            "crt" => "CRT Scanline",
                            "bilinear" => "Bilinear",
                            "nearest" => "Nearest",
                            "dlss" => "DLSS (Auto -> FSR)",
                            _ => "FSR / RCAS",
                        };
                        egui::ComboBox::from_label(t(&lang, "upscaler"))
                            .selected_text(up_label)
                            .show_ui(ui, |ui| {
                                for (val, lbl) in [
                                    ("fsr", "FSR / RCAS"),
                                    ("nis", "NIS Sharpen"),
                                    ("bicubic", "Bicubic"),
                                    ("lanczos3", "Lanczos3"),
                                    ("xbrz", "xBRZ Smooth"),
                                    ("crt", "CRT Scanline"),
                                    ("bilinear", "Bilinear"),
                                    ("nearest", "Nearest"),
                                    ("dlss", "DLSS (Auto -> FSR)"),
                                ] {
                                    if ui
                                        .selectable_label(self.settings.upscaler == val, lbl)
                                        .clicked()
                                    {
                                        self.settings.upscaler = val.to_owned();
                                        self.save_settings();
                                    }
                                }
                            });
                    });
                });

                ui.add_space(12.0);

                self.install_rust_checkbox(ui);
                ui.add_space(8.0);

                // Main actions.
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if play_button(ui, t(&lang, "play")).clicked() {
                            self.save_settings();
                            self.start_play();
                        }
                        if ui.button(t(&lang, "verify")).clicked() {
                            self.save_settings();
                            self.start_verify();
                        }
                        if ui.button(t(&lang, "prepare")).clicked() {
                            self.save_settings();
                            self.start_prepare();
                        }
                        if ui.button(t(&lang, "open_saves")).clicked() {
                            let _ = runner::open_folder(&self.data_dir.join("saves"));
                        }
                        if ui.button(t(&lang, "open_logs")).clicked() {
                            let _ = runner::open_folder(&self.data_dir.join("logs"));
                        }
                    });
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    let mut status_text = self.status.clone();
                    if let Some(started) = self.started_at {
                        let secs = started.elapsed().as_secs();
                        status_text.push_str(&format!(" ({}:{:02})", secs / 60, secs % 60));
                    }
                    ui.label(egui::RichText::new(status_text).color(BEAM_LIGHT));
                });
                ui.label(
                    egui::RichText::new(t(&lang, "controls_hint"))
                        .color(INK_MUTED)
                        .size(12.0),
                );

                ui.add_space(8.0);

                // Activity log (read-only but selectable, plus one-click Copy button).
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(t(&lang, "log_heading"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let has_log = !self.log.is_empty();
                            if ui
                                .add_enabled(has_log, egui::Button::new(t(&lang, "copy_log")))
                                .clicked()
                            {
                                ctx.copy_text(self.log.clone());
                                self.copied_at = Some(Instant::now());
                            }
                            if let Some(at) = self.copied_at {
                                if at.elapsed().as_secs() < 3 {
                                    ui.label(
                                        egui::RichText::new(t(&lang, "copied"))
                                            .color(BEAM_LIGHT)
                                            .size(12.0),
                                    );
                                } else {
                                    self.copied_at = None;
                                }
                            }
                        });
                    });
                    egui::ScrollArea::vertical()
                        .max_height(ui.available_height().max(120.0))
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            let mut log_view = self.log.as_str();
                            ui.add(
                                egui::TextEdit::multiline(&mut log_view)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                });
            });

    }
}

fn card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(NAVY_PANEL)
        .stroke(egui::Stroke::new(1.0, EDGE))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, add_contents);
}

fn play_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = Some(INK_DARK);
        let widgets = &mut ui.visuals_mut().widgets;
        for (visual, fill) in [
            (&mut widgets.inactive, BEAM_GOLD),
            (&mut widgets.hovered, BEAM_LIGHT),
            (&mut widgets.active, BEAM_LIGHT),
            (&mut widgets.open, BEAM_LIGHT),
        ] {
            visual.bg_fill = fill;
            visual.weak_bg_fill = fill;
            visual.fg_stroke = egui::Stroke::new(1.0, INK_DARK);
        }
        widgets.active.bg_stroke = egui::Stroke::new(2.0, INK_DARK);
        ui.add_sized([168.0, 38.0], egui::Button::new(egui::RichText::new(label).strong()))
    })
    .inner
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let icon = eframe::icon_data::from_png_bytes(CURVAFARO_LOGO).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture("curvafaro-logo", image, egui::TextureOptions::LINEAR))
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(INK_LIGHT);
    visuals.panel_fill = SEA_DARK;
    visuals.window_fill = NAVY_PANEL;
    visuals.window_stroke = egui::Stroke::new(1.0, EDGE);
    visuals.extreme_bg_color = LOG_BG;
    visuals.faint_bg_color = NAVY_PANEL;
    visuals.hyperlink_color = BEAM_LIGHT;
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = egui::Stroke::new(1.0, BEAM_GOLD);
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
    ] {
        w.bg_fill = NAVY_PANEL;
        w.weak_bg_fill = NAVY_PANEL;
        w.bg_stroke = egui::Stroke::new(1.0, EDGE);
        w.fg_stroke = egui::Stroke::new(1.0, INK_LIGHT);
    }
    for w in [&mut visuals.widgets.hovered, &mut visuals.widgets.open] {
        w.bg_fill = HOVER;
        w.weak_bg_fill = HOVER;
        w.bg_stroke = egui::Stroke::new(1.0, BEAM_GOLD);
        w.fg_stroke = egui::Stroke::new(1.0, INK_LIGHT);
    }
    visuals.widgets.active.bg_fill = SELECTED;
    visuals.widgets.active.weak_bg_fill = SELECTED;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, BEAM_GOLD);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, INK_LIGHT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    ctx.set_style(style);
}

pub fn run(settings: Settings, data_dir: PathBuf) -> Result<(), String> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Curvafaro — Sega GT Launcher")
        .with_inner_size([760.0, 560.0])
        .with_min_inner_size([600.0, 440.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(CURVAFARO_LOGO) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Curvafaro",
        options,
        Box::new(move |cc| Ok(Box::new(LauncherApp::new(cc, settings, data_dir)))),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curvafaro_logo_png_decodes() {
        let icon = eframe::icon_data::from_png_bytes(CURVAFARO_LOGO).unwrap();
        assert!(icon.width > 0 && icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }

    fn run_checkbox_frame(
        ctx: &egui::Context,
        app: &mut LauncherApp,
        events: Vec<egui::Event>,
    ) -> egui::Rect {
        let input = egui::RawInput { events, ..Default::default() };
        let mut rect = egui::Rect::NOTHING;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                rect = app.install_rust_checkbox(ui).rect;
            });
        });
        rect
    }

    #[test]
    fn install_rust_checkbox_defaults_on_and_toggles() {
        let dir = std::env::temp_dir().join(format!("curvafaro-gui-checkbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let mut app = LauncherApp::new_with_ctx(&ctx, Settings::default(), dir.clone());
        assert!(app.install_rust);
        let rect = run_checkbox_frame(&ctx, &mut app, vec![]);
        let pos = egui::pos2(rect.left() + rect.height() * 0.5, rect.center().y);
        run_checkbox_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        run_checkbox_frame(&ctx, &mut app, vec![button(true)]);
        run_checkbox_frame(&ctx, &mut app, vec![button(false)]);
        assert!(!app.install_rust);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
