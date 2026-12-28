//! Disc discovery, backend resolution, headless prepare, and game launch.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::Settings;

#[derive(Clone, Debug)]
pub struct ResolvedBackend {
    pub program: PathBuf,
    pub is_diag: bool,
}

/// Ensures standard data subdirectories (`saves`, `logs`, `cache`) exist.
pub fn ensure_data_dirs(data_dir: &Path) {
    for sub in ["saves", "logs", "cache"] {
        let _ = fs::create_dir_all(data_dir.join(sub));
    }
}

pub fn log_file(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("launcher.log")
}

pub fn append_log(data_dir: &Path, line: &str) {
    ensure_data_dirs(data_dir);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file(data_dir))
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Searches common local folders for `Sega GT.nrg` when no path is configured yet.
pub fn detect_default_disc() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SEGAGT_DISC") {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        for up in [".", "..", "../..", "../../.."] {
            candidates.push(cwd.join(up).join("Sega GT.nrg"));
            candidates.push(cwd.join(up).join("segagt").join("Sega GT.nrg"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for up in [".", "..", "../..", "../../.."] {
                candidates.push(dir.join(up).join("Sega GT.nrg"));
                candidates.push(dir.join(up).join("segagt").join("Sega GT.nrg"));
            }
        }
    }
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(var) {
            candidates.push(Path::new(&home).join("Sega GT.nrg"));
            candidates.push(Path::new(&home).join("Downloads").join("Sega GT.nrg"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_owned()
    }
}

/// Candidate directories where `segagt` and `diag` executables may live.
fn search_roots(data_dir: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.push(
        data_dir
            .join("cache")
            .join("native-build")
            .join("target")
            .join("release"),
    );
    roots.push(
        data_dir
            .join("cache")
            .join("bootstrap")
            .join("target")
            .join("release"),
    );
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
            // Dev tree: crates/curvafaro-launcher/target/{debug,release}/curvafaro-launcher.exe
            for ancestor in dir.ancestors().take(5) {
                roots.push(ancestor.join("target").join("release"));
                roots.push(ancestor.join("target").join("boot-test"));
                roots.push(ancestor.join("target").join("debug"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        roots.push(cwd.join("target").join("release"));
        roots.push(cwd.join("target").join("boot-test"));
        roots.push(cwd.join("target").join("debug"));
    }
    roots
}

pub fn find_binary(stem: &str, data_dir: &Path) -> Option<PathBuf> {
    let name = exe_name(stem);
    search_roots(data_dir)
        .into_iter()
        .map(|root| root.join(&name))
        .find(|path| path.is_file())
}

/// Finds the Curvafaro package root, not the nested launcher crate.
pub fn find_source_root() -> Option<PathBuf> {
    let is_root = |p: &Path| {
        p.join("Cargo.toml").is_file()
            && p.join("src").join("main.rs").is_file()
            && p.join("RELEASE-ALLOWLIST.txt").is_file()
            && p.join("functions.extra").is_file()
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if is_root(dir) {
                return Some(dir.to_path_buf());
            }
            for ancestor in dir.ancestors() {
                if is_root(ancestor) {
                    return Some(ancestor.to_path_buf());
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            if is_root(ancestor) {
                return Some(ancestor.to_path_buf());
            }
        }
    }
    None
}

/// Finds an existing bootstrap `segagt` binary, or compiles it locally from clean sources
/// inside `{data}/cache/bootstrap` so no game binary ever ships precompiled in releases.
pub fn ensure_bootstrap_segagt(
    data_dir: &Path,
    mut on_line: impl FnMut(&str),
) -> Result<(PathBuf, Option<PathBuf>), String> {
    let source_root = find_source_root();
    let source_root_display = source_root
        .as_ref()
        .map_or_else(|| "<none>".to_owned(), |path| path.display().to_string());
    on_line(&format!(
        "Source package root selected by launcher: {source_root_display}"
    ));
    if let Some(existing) = find_bootstrap_segagt(data_dir) {
        return Ok((existing, source_root));
    }
    let Some(src) = source_root else {
        return Err(
            "Clean Curvafaro Rust package (`Cargo.toml`, `src/main.rs`, `RELEASE-ALLOWLIST.txt`, and `functions.extra`) was not found in the launcher executable or current-directory ancestor search."
                .to_owned(),
        );
    };
    let bootstrap_target = data_dir.join("cache").join("bootstrap").join("target");
    fs::create_dir_all(&bootstrap_target).map_err(|e| e.to_string())?;
    on_line("progress 0 0/5 Compiling local bootstrap translator from clean Rust sources");
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&src)
        .env("CARGO_TARGET_DIR", &bootstrap_target)
        .args(["build", "--release", "--locked", "--offline"]);
    let code = run_streaming(cmd, data_dir, &mut on_line)?;
    if code != 0 {
        return Err(format!(
            "Could not compile local bootstrap from sources (exit code {code}). Install stable Rust (cargo) and Windows C++ build tools."
        ));
    }
    let built = bootstrap_target.join("release").join(exe_name("segagt"));
    if !built.is_file() {
        return Err(
            "Bootstrap cargo build succeeded, but segagt executable was not produced.".to_owned(),
        );
    }
    Ok((built, Some(src)))
}

/// Finds only the dedicated bootstrap cache or a sibling bootstrap executable.
pub fn find_bootstrap_segagt(data_dir: &Path) -> Option<PathBuf> {
    let name = exe_name("segagt");
    let cached = data_dir
        .join("cache")
        .join("bootstrap")
        .join("target")
        .join("release")
        .join(&name);
    if cached.is_file() {
        return Some(cached);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(&name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    None
}

/// Resolves which runtime binary to launch according to the user's selected backend.
pub fn resolve_play_backend(settings: &Settings, data_dir: &Path) -> Option<ResolvedBackend> {
    let native_built = data_dir
        .join("cache")
        .join("native-build")
        .join("target")
        .join("release")
        .join(exe_name("segagt"));
    let native_any = if native_built.is_file() {
        Some(native_built)
    } else {
        find_binary("segagt", data_dir)
    };
    let diag = find_binary("diag", data_dir);

    match settings.runtime_backend.as_str() {
        "native" => native_any.map(|program| ResolvedBackend {
            program,
            is_diag: false,
        }),
        "interpreter" => diag.map(|program| ResolvedBackend {
            program,
            is_diag: true,
        }),
        _ => {
            // In auto mode prefer a prepared native AOT build; otherwise fall back
            // to diag --window so the user can test the live Sega GT boot immediately.
            let prepared = data_dir
                .join("cache")
                .join("native-build")
                .join("prepare.done")
                .is_file();
            if !prepared {
                if let Some(program) = diag {
                    return Some(ResolvedBackend {
                        program,
                        is_diag: true,
                    });
                }
            }
            if let Some(program) = native_any {
                Some(ResolvedBackend {
                    program,
                    is_diag: false,
                })
            } else {
                diag.map(|program| ResolvedBackend {
                    program,
                    is_diag: true,
                })
            }
        }
    }
}

pub fn validate_disc_path(disc: &Path) -> Result<(), String> {
    if !disc.is_file() {
        return Err(format!("Disc image not found: {}", disc.display()));
    }
    let ok_ext = disc
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("nrg") || ext.eq_ignore_ascii_case("iso"));
    if !ok_ext {
        return Err("Unsupported disc format. Choose a European Sega GT .nrg image.".to_owned());
    }
    Ok(())
}

/// Runs a subprocess and forwards each stdout/stderr line to `on_line` and the log file.
fn run_streaming(
    mut cmd: Command,
    data_dir: &Path,
    mut on_line: impl FnMut(&str),
) -> Result<i32, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start process: {e}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut handles = Vec::new();
    if let Some(out) = stdout {
        let tx_out = tx.clone();
        handles.push(std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx_out.send(line);
            }
        }));
    }
    if let Some(err) = stderr {
        let tx_err = tx.clone();
        handles.push(std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = tx_err.send(line);
            }
        }));
    }
    drop(tx);

    for line in rx {
        append_log(data_dir, &line);
        on_line(&line);
    }
    for handle in handles {
        let _ = handle.join();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    Ok(status.code().unwrap_or(1))
}

/// Verifies the selected `.nrg` disc image using `segagt --verify-disc` (or `diag` fallback).
pub fn verify_disc(
    disc: &Path,
    data_dir: &Path,
    mut on_line: impl FnMut(&str),
) -> Result<(), String> {
    validate_disc_path(disc)?;
    let (segagt, source_root) = ensure_bootstrap_segagt(data_dir, &mut on_line)?;
    let mut cmd = Command::new(&segagt);
    cmd.args(["--verify-disc", "--disc"])
        .arg(disc)
        .env("RECOMPLAUNCHER_DATA", data_dir);
    if let Some(src) = source_root {
        cmd.env("SEGAGT_PACKAGE_ROOT", src);
    }
    on_line(&format!("Running: {} --verify-disc", segagt.display()));
    let code = run_streaming(cmd, data_dir, &mut on_line)?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("Verification failed (exit code {code})"))
    }
}

/// Runs the Easy Setup / local AOT preparation step.
pub fn run_prepare(
    disc: &Path,
    data_dir: &Path,
    lang: &str,
    mut on_line: impl FnMut(&str),
) -> Result<(), String> {
    if let Err(err) = validate_disc_path(disc) {
        on_line(&format!(
            "wrong-input game {}",
            crate::i18n::t(lang, "wrong_copy")
        ));
        return Err(err);
    }
    let (segagt, source_root) = ensure_bootstrap_segagt(data_dir, &mut on_line)?;
    let mut cmd = Command::new(&segagt);
    cmd.arg("--launcher-prepare")
        .arg(format!("--disc={}", disc.display()))
        .env("RECOMPLAUNCHER_DATA", data_dir)
        .env("SEGAGT_SETUP_LANG", lang);
    if let Some(src) = source_root {
        cmd.env("SEGAGT_PACKAGE_ROOT", src);
    }
    let code = run_streaming(cmd, data_dir, &mut on_line)?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("Prepare failed with exit code {code}"))
    }
}

/// Launches the interactive game window (used by both GUI Play button and `play` CLI).
pub fn spawn_game(
    disc: &Path,
    settings: &Settings,
    data_dir: &Path,
) -> Result<(PathBuf, std::process::Child), String> {
    validate_disc_path(disc)?;
    let Some(backend) = resolve_play_backend(settings, data_dir) else {
        return Err(
            "No runnable game binary found (expected `diag.exe` or `segagt.exe`). Build with `cargo build --release --bin diag` or run Translate & Build."
                .to_owned(),
        );
    };
    let mut cmd = Command::new(&backend.program);
    cmd.env("RECOMPLAUNCHER_DATA", data_dir)
        .env("SEGAGT_RESOLUTION", &settings.game_resolution)
        .env("SEGAGT_SCREEN_MODE", &settings.screen_mode);
    if backend.is_diag {
        cmd.arg("--disc").arg(disc).arg("--window");
    } else {
        cmd.arg("--native-window").arg("--disc").arg(disc);
    }
    append_log(
        data_dir,
        &format!(
            "Launching {} ({}) with disc {}",
            backend.program.display(),
            if backend.is_diag {
                "interpreter window"
            } else {
                "native AOT window"
            },
            disc.display()
        ),
    );
    let child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", backend.program.display()))?;
    Ok((backend.program, child))
}

/// Opens a folder in the OS file manager.
pub fn open_folder(path: &Path) -> Result<(), String> {
    let _ = fs::create_dir_all(path);
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}
