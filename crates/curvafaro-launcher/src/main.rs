//! Curvafaro desktop GUI & RecompLauncher bridge.
//!
//! - No command: opens the Curvafaro desktop launcher window.
//! - `prepare --disc=<path>`: windowless RecompLauncher Easy Setup step.
//! - `play --disc=<path>`: starts Sega GT directly in its window (`opens: "game"`).
//! - `verify --disc=<path>`: verifies the disc image from the CLI.

mod config;
mod gui;
mod i18n;
mod runner;
mod toolchain;

use std::io::{self, Write};
use std::path::PathBuf;

fn arg_value(args: &[String], name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    args.iter()
        .find_map(|a| a.strip_prefix(&prefix).map(str::to_owned))
        .or_else(|| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone()))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let command = args.get(1).map(String::as_str).unwrap_or("");
    let data_dir = config::data_dir();
    runner::ensure_data_dirs(&data_dir);

    let settings_path = data_dir.join("settings.toml");
    let mut settings = config::Settings::load(&settings_path);
    if let Some(disc) = arg_value(&args, "--disc").or_else(|| arg_value(&args, "--game")) {
        settings.disc_path = disc;
        let _ = settings.save(&settings_path);
    }

    let install_rust = args.iter().any(|a| a == "--install-rust");
    let result = match command {
        "" => gui::run(settings, data_dir),
        "prepare" => {
            let disc = PathBuf::from(&settings.disc_path);
            let lang = settings.ui_language.clone();
            runner::run_prepare(&disc, &data_dir, &lang, install_rust, |line| {
                println!("{line}");
                let _ = io::stdout().flush();
            })
        }
        "play" => {
            let disc = PathBuf::from(&settings.disc_path);
            match runner::prepare_and_spawn_game(&disc, &settings, &data_dir, install_rust, |line| {
                println!("{line}");
                let _ = io::stdout().flush();
            }) {
                Ok((_, mut child)) => match child.wait() {
                    Ok(status) if status.success() => Ok(()),
                    Ok(status) => Err(format!("Game exited with {status}")),
                    Err(err) => Err(err.to_string()),
                },
                Err(err) => Err(err),
            }
        }
        "verify" => {
            let disc = PathBuf::from(&settings.disc_path);
            runner::verify_disc(&disc, &data_dir, false, |line| {
                println!("{line}");
                let _ = io::stdout().flush();
            })
        }
        "--help" | "-h" | "help" => {
            println!("Curvafaro Launcher");
            println!("  curvafaro-launcher                  Open the desktop GUI");
            println!("  curvafaro-launcher prepare --disc=PATH  Windowless RecompLauncher setup");
            println!("  curvafaro-launcher play --disc=PATH     Launch directly into the game");
            println!("  curvafaro-launcher verify --disc=PATH   Verify the disc image");
            Ok(())
        }
        other => Err(format!("Unknown command: {other}. Run with --help for usage.")),
    };

    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
