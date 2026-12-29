//! Launcher settings stored in `{data}/settings.toml`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub ui_language: String,
    pub disc_path: String,
    pub game_resolution: String,
    pub screen_mode: String,
    pub runtime_backend: String,
    pub renderer: String,
    pub internal_scale: String,
    pub upscaler: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_language: detect_default_language().to_owned(),
            disc_path: String::new(),
            game_resolution: "auto".to_owned(),
            screen_mode: "windowed".to_owned(),
            runtime_backend: "auto".to_owned(),
            renderer: if cfg!(windows) { "gpu" } else { "cpu" }.to_owned(),
            internal_scale: "2x".to_owned(),
            upscaler: "fsr".to_owned(),
        }
    }
}

fn detect_default_language() -> &'static str {
    for key in ["SEGAGT_SETUP_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            let lang = value.trim().split(['-', '_', '.', '@']).next();
            if lang.is_some_and(|l| l.eq_ignore_ascii_case("it")) {
                return "it";
            }
            if !value.trim().is_empty() {
                return "en";
            }
        }
    }
    "en"
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut settings = Self::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return settings;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, raw)) = line.split_once('=') else {
                continue;
            };
            let value = unescape_toml_string(raw.trim());
            match key.trim() {
                "ui_language" => settings.ui_language = value,
                "disc_path" => settings.disc_path = value,
                "game_resolution" => settings.game_resolution = value,
                "screen_mode" => settings.screen_mode = value,
                "runtime_backend" => settings.runtime_backend = value,
                "renderer" => settings.renderer = value,
                "internal_scale" => settings.internal_scale = value,
                "upscaler" => settings.upscaler = value,
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let body = format!(
            "# Curvafaro launcher settings\nui_language = {}\ndisc_path = {}\ngame_resolution = {}\nscreen_mode = {}\nruntime_backend = {}\nrenderer = {}\ninternal_scale = {}\nupscaler = {}\n",
            escape_toml_string(&self.ui_language),
            escape_toml_string(&self.disc_path),
            escape_toml_string(&self.game_resolution),
            escape_toml_string(&self.screen_mode),
            escape_toml_string(&self.runtime_backend),
            escape_toml_string(&self.renderer),
            escape_toml_string(&self.internal_scale),
            escape_toml_string(&self.upscaler),
        );
        std::fs::write(path, body).map_err(|e| e.to_string())
    }
}

pub fn escape_toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(&mut out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn unescape_toml_string(raw: &str) -> String {
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Returns the single data directory used for settings, saves, logs, and local builds.
/// Follows RecompLauncher's `RECOMPLAUNCHER_DATA` environment contract first.
pub fn data_dir() -> PathBuf {
    for key in ["RECOMPLAUNCHER_DATA", "SEGAGT_DATA"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return PathBuf::from(value);
            }
        }
    }
    if cfg!(windows) {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Path::new(&appdata).join("curvafaro");
        }
    }
    if cfg!(target_os = "macos") {
        if let Ok(home) = std::env::var("HOME") {
            return Path::new(&home).join("Library/Application Support/curvafaro");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return Path::new(&home).join(".local/share/curvafaro");
    }
    PathBuf::from("recompdata")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_preserves_windows_paths() {
        let dir = std::env::temp_dir().join("curvafaro-launcher-settings-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.toml");
        let expected = Settings {
            ui_language: "it".to_owned(),
            disc_path: r"C:\Users\pietr\progetti\segagt\Sega GT.nrg".to_owned(),
            game_resolution: "1280x720".to_owned(),
            screen_mode: "fullscreen".to_owned(),
            runtime_backend: "interpreter".to_owned(),
            renderer: "gpu".to_owned(),
            internal_scale: "4k".to_owned(),
            upscaler: "nis".to_owned(),
        };
        expected.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded, expected);
        let _ = std::fs::remove_file(&path);
    }
}
