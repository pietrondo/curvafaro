//! Desktop GUI for Curvafaro (egui / eframe).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Instant;

use eframe::egui;

use crate::config::Settings;
use crate::i18n::{is_italian, t};
use crate::runner;

const CURVAFARO_LOGO: &[u8] = include_bytes!("../../../assets/branding/curvafaro.png");

// Curvafaro coastal lighthouse & Sega GT palette.
const SEA_DARK: egui::Color32 = egui::Color32::from_rgb(0x0E, 0x1D, 0x26);
const NAVY_PANEL: egui::Color32 = egui::Color32::from_rgb(0x15, 0x2C, 0x39);
const EDGE: egui::Color32 = egui::Color32::from_rgb(0x2F, 0x52, 0x66);
const BEAM_GOLD: egui::Color32 = egui::Color32::from_rgb(0xFB, 0xC4, 0x33);
const BEAM_LIGHT: egui::Color32 = egui::Color32::from_rgb(0xFF, 0xD8, 0x6B);
const INK_LIGHT: egui::Color32 = egui::Color32::from_rgb(0xF1, 0xF5, 0xF9);
const INK_MUTED: egui::Color32 = egui::Color32::from_rgb(0x9F, 0xB7, 0xC6);
const INK_DARK: egui::Color32 = egui::Color32::from_rgb(0x10, 0x20, 0x2B);
const LOG_BG: egui::Color32 = egui::Color32::from_rgb(0x09, 0x13, 0x1A);
const HOVER: egui::Color32 = egui::Color32::from_rgb(0x20, 0x3E, 0x4F);
const SELECTED: egui::Color32 = egui::Color32::from_rgb(0x2A, 0x50, 0x66);

enum WorkerEvent {
    Log(String),
    Done { ok: bool, message: String },
}

pub struct LauncherApp {
    settings: Settings,
    data_dir: PathBuf,
    settings_path: PathBuf,
    status: String,
    log: String,
    busy: bool,
    started_at: Option<Instant>,
    copied_at: Option<Instant>,
    logo: Option<egui::TextureHandle>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>, mut settings: Settings, data_dir: PathBuf) -> Self {
        if settings.disc_path.trim().is_empty() {
            if let Some(found) = runner::detect_default_disc() {
                settings.disc_path = found.display().to_string();
            }
        }
        let settings_path = data_dir.join("settings.toml");
        let _ = settings.save(&settings_path);
        let status = t(&settings.ui_language, "status_ready").to_owned();
        let (tx, rx) = mpsc::channel();
        let logo = load_logo(&cc.egui_ctx);
        Self {
            settings,
            data_dir,
            settings_path,
            status,
            log: String::new(),
            busy: false,
            started_at: None,
            copied_at: None,
            logo,
            tx,
            rx,
        }
    }

    fn save_settings(&self) {
        let _ = self.settings.save(&self.settings_path);
    }

    fn push_log(&mut self, line: &str) {
        if !self.log.is_empty() {
            self.log.push('\n');
        }
        self.log.push_str(line);
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::Log(line) => self.push_log(&line),
                WorkerEvent::Done { ok, message } => {
                    self.busy = false;
                    self.started_at = None;
                    self.status = if ok {
                        message
                    } else {
                        format!("Error: {message}")
                    };
                }
            }
        }
    }

    fn start_verify(&mut self) {
        let disc = PathBuf::from(self.settings.disc_path.trim());
        if !disc.is_file() {
            self.status = t(&self.settings.ui_language, "missing_disc").to_owned();
            return;
        }
        self.busy = true;
        self.started_at = Some(Instant::now());
        self.status = t(&self.settings.ui_language, "status_busy").to_owned();
        self.log.clear();
        let tx = self.tx.clone();
        let data_dir = self.data_dir.clone();
        thread::spawn(move || {
            let result = runner::verify_disc(&disc, &data_dir, |line| {
                let _ = tx.send(WorkerEvent::Log(line.to_owned()));
            });
            match result {
                Ok(()) => {
                    let _ = tx.send(WorkerEvent::Done {
                        ok: true,
                        message: "Disc verification completed.".to_owned(),
                    });
                }
                Err(err) => {
                    let _ = tx.send(WorkerEvent::Done {
                        ok: false,
                        message: err,
                    });
                }
            }
        });
    }

    fn start_prepare(&mut self) {
        let disc = PathBuf::from(self.settings.disc_path.trim());
        if !disc.is_file() {
            self.status = t(&self.settings.ui_language, "missing_disc").to_owned();
            return;
        }
        self.busy = true;
        self.started_at = Some(Instant::now());
        self.status = t(&self.settings.ui_language, "status_busy").to_owned();
        self.log.clear();
        let tx = self.tx.clone();
        let data_dir = self.data_dir.clone();
        let lang = self.settings.ui_language.clone();
        thread::spawn(move || {
            let result = runner::run_prepare(&disc, &data_dir, &lang, |line| {
                let _ = tx.send(WorkerEvent::Log(line.to_owned()));
            });
            match result {
                Ok(()) => {
                    let _ = tx.send(WorkerEvent::Done {
                        ok: true,
                        message: "Build ready.".to_owned(),
                    });
                }
                Err(err) => {
                    let _ = tx.send(WorkerEvent::Done {
                        ok: false,
                        message: err,
                    });
                }
            }
        });
    }

    fn start_play(&mut self) {
        let disc = PathBuf::from(self.settings.disc_path.trim());
        if !disc.is_file() {
            self.status = t(&self.settings.ui_language, "missing_disc").to_owned();
            return;
        }
        self.busy = true;
        self.started_at = Some(Instant::now());
        self.status = t(&self.settings.ui_language, "status_busy").to_owned();
        self.log.clear();
        let tx = self.tx.clone();
        let settings = self.settings.clone();
        let data_dir = self.data_dir.clone();
        thread::spawn(move || {
            let result = runner::prepare_and_spawn_game(&disc, &settings, &data_dir, |line| {
                let _ = tx.send(WorkerEvent::Log(line.to_owned()));
            });
            match result {
                Ok((program, _child)) => {
                    let _ = tx.send(WorkerEvent::Done {
                        ok: true,
                        message: format!("Started {}", program.display()),
                    });
                }
                Err(err) => {
                    let _ = tx.send(WorkerEvent::Done {
                        ok: false,
                        message: err,
                    });
                }
            }
        });
    }
}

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
                                .add_filter("Dreamcast disc images (.nrg, .cdi, .iso)", &["nrg", "cdi", "iso"])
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
                                            || extension.eq_ignore_ascii_case("iso")
                                    });
                                if supported {
                                    self.settings.disc_path = path.display().to_string();
                                    self.save_settings();
                                } else {
                                    self.status = "Choose an .nrg, .cdi, or .iso disc image.".to_owned();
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

                // Settings card.
                card(ui, |ui| {
                    ui.strong(t(&lang, "settings_heading"));
                    ui.horizontal_wrapped(|ui| {
                        let backend_label = match self.settings.runtime_backend.as_str() {
                            "native" => t(&lang, "backend_native"),
                            "interpreter" => t(&lang, "backend_interp"),
                            _ => t(&lang, "backend_auto"),
                        };
                        egui::ComboBox::from_label(t(&lang, "backend"))
                            .selected_text(backend_label)
                            .show_ui(ui, |ui| {
                                for (val, key) in [
                                    ("auto", "backend_auto"),
                                    ("native", "backend_native"),
                                    ("interpreter", "backend_interp"),
                                ] {
                                    if ui
                                        .selectable_label(
                                            self.settings.runtime_backend == val,
                                            t(&lang, key),
                                        )
                                        .clicked()
                                    {
                                        self.settings.runtime_backend = val.to_owned();
                                        self.save_settings();
                                    }
                                }
                            });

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
}
