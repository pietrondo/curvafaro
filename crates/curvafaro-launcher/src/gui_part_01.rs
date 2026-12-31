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
    install_rust: bool,
    started_at: Option<Instant>,
    copied_at: Option<Instant>,
    logo: Option<egui::TextureHandle>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>, settings: Settings, data_dir: PathBuf) -> Self {
        Self::new_with_ctx(&cc.egui_ctx, settings, data_dir)
    }

    fn new_with_ctx(ctx: &egui::Context, mut settings: Settings, data_dir: PathBuf) -> Self {
        if settings.disc_path.trim().is_empty() {
            if let Some(found) = runner::detect_default_disc() {
                settings.disc_path = found.display().to_string();
            }
        }
        let settings_path = data_dir.join("settings.toml");
        let _ = settings.save(&settings_path);
        let status = t(&settings.ui_language, "status_ready").to_owned();
        let (tx, rx) = mpsc::channel();
        let logo = load_logo(ctx);
        Self {
            settings,
            data_dir,
            settings_path,
            status,
            log: String::new(),
            busy: false,
            install_rust: true,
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

    fn install_rust_checkbox(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let lang = self.settings.ui_language.clone();
        ui.checkbox(&mut self.install_rust, t(&lang, "install_rust"))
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
        let install_rust = self.install_rust;
        thread::spawn(move || {
            let result = runner::verify_disc(&disc, &data_dir, install_rust, |line| {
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
        let install_rust = self.install_rust;
        thread::spawn(move || {
            let result = runner::run_prepare(&disc, &data_dir, &lang, install_rust, |line| {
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
        let install_rust = self.install_rust;
        thread::spawn(move || {
            let result = runner::prepare_and_spawn_game(&disc, &settings, &data_dir, install_rust, |line| {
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

