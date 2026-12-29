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
    const DISC_NAMES: &[&str] = &["Sega GT.nrg", "Sega GT (Europe)[DCP].cdi"];
    if let Ok(cwd) = std::env::current_dir() {
        for up in [".", "..", "../..", "../../.."] {
            for name in DISC_NAMES {
                candidates.push(cwd.join(up).join(name));
                candidates.push(cwd.join(up).join("segagt").join(name));
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for up in [".", "..", "../..", "../../.."] {
                for name in DISC_NAMES {
                    candidates.push(dir.join(up).join(name));
                    candidates.push(dir.join(up).join("segagt").join(name));
                }
            }
        }
    }
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(var) {
            for name in DISC_NAMES {
                candidates.push(Path::new(&home).join(name));
                candidates.push(Path::new(&home).join("Downloads").join(name));
            }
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

/// Computes a deterministic fingerprint of the launcher's clean Rust source tree
/// so cached `bootstrap` and `diag` binaries automatically rebuild whenever the
/// launcher or runtime sources change.
pub fn source_fingerprint(src: &Path) -> Result<String, String> {
    let allowlist = fs::read_to_string(src.join("RELEASE-ALLOWLIST.txt"))
        .map_err(|e| format!("Cannot read RELEASE-ALLOWLIST.txt: {e}"))?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    };
    mix(&mut hash, env!("CARGO_PKG_VERSION").as_bytes());
    let mut files: Vec<&str> = allowlist
        .lines()
        .map(str::trim)
        .filter(|name| {
            matches!(
                *name,
                "Cargo.toml"
                    | "Cargo.lock"
                    | "build.rs"
                    | "functions.extra"
                    | "RELEASE-ALLOWLIST.txt"
            ) || (name.starts_with("src/") && !name.starts_with("src/gen/") && name.ends_with(".rs"))
        })
        .collect();
    files.sort_unstable();
    for rel in files {
        let bytes = fs::read(src.join(rel))
            .map_err(|e| format!("Cannot read {rel} in {}: {e}", src.display()))?;
        mix(&mut hash, rel.as_bytes());
        mix(&mut hash, &[0]);
        mix(&mut hash, &(bytes.len() as u64).to_le_bytes());
        mix(&mut hash, &bytes);
    }
    Ok(format!("{}-{hash:016x}", env!("CARGO_PKG_VERSION")))
}

/// Finds a coherent bootstrap `segagt` binary matching the current sources, or compiles
/// it locally inside `{data}/cache/bootstrap` so no game binary ever ships precompiled.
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
    let Some(src) = source_root else {
        if let Some(existing) = find_bootstrap_segagt(data_dir) {
            return Ok((existing, None));
        }
        return Err(
            "Clean Curvafaro Rust package (`Cargo.toml`, `src/main.rs`, `RELEASE-ALLOWLIST.txt`, and `functions.extra`) was not found in the launcher executable or current-directory ancestor search."
                .to_owned(),
        );
    };
    let expected_stamp = source_fingerprint(&src)?;
    let bootstrap_dir = data_dir.join("cache").join("bootstrap");
    let bootstrap_target = bootstrap_dir.join("target");
    let stamp_path = bootstrap_dir.join("bootstrap.stamp");
    let built = bootstrap_target.join("release").join(exe_name("segagt"));
    if built.is_file()
        && fs::read_to_string(&stamp_path)
            .ok()
            .is_some_and(|s| s.trim() == expected_stamp)
    {
        return Ok((built, Some(src)));
    }
    fs::create_dir_all(&bootstrap_target).map_err(|e| e.to_string())?;
    on_line("progress 0 0/5 Compiling local bootstrap translator from current Rust sources");
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&src)
        .env("CARGO_TARGET_DIR", &bootstrap_target)
        .env("RUSTFLAGS", "-Awarnings")
        .args(["build", "--release", "--bin", "segagt", "--locked", "--offline"]);
    let code = run_streaming(cmd, data_dir, &mut on_line)?;
    if code != 0 {
        return Err(format!(
            "Could not compile local bootstrap from sources (exit code {code}). Install stable Rust (cargo) and Windows C++ build tools."
        ));
    }
    if !built.is_file() {
        return Err(
            "Bootstrap cargo build succeeded, but segagt executable was not produced.".to_owned(),
        );
    }
    let _ = fs::write(&stamp_path, &expected_stamp);
    Ok((built, Some(src)))
}

/// Ensures an up-to-date interpreter preview binary (`diag`) matching the current launcher sources.
pub fn ensure_coherent_diag(
    data_dir: &Path,
    mut on_line: impl FnMut(&str),
) -> Result<PathBuf, String> {
    let Some(src) = find_source_root() else {
        return find_binary("diag", data_dir).ok_or_else(|| {
            "No runnable `diag` binary or clean Curvafaro Rust sources found.".to_owned()
        });
    };
    let expected_stamp = source_fingerprint(&src)?;
    let diag_dir = data_dir.join("cache").join("diag");
    let diag_target = diag_dir.join("target");
    let stamp_path = diag_dir.join("diag.stamp");
    let built = diag_target.join("release").join(exe_name("diag"));
    if built.is_file()
        && fs::read_to_string(&stamp_path)
            .ok()
            .is_some_and(|s| s.trim() == expected_stamp)
    {
        return Ok(built);
    }
    fs::create_dir_all(&diag_target).map_err(|e| e.to_string())?;
    on_line("Compiling coherent interpreter preview (`diag`) from current Rust sources...");
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&src)
        .env("CARGO_TARGET_DIR", &diag_target)
        .env("RUSTFLAGS", "-Awarnings")
        .args(["build", "--release", "--bin", "diag", "--locked", "--offline"]);
    let code = run_streaming(cmd, data_dir, &mut on_line)?;
    if code != 0 {
        return Err(format!(
            "Could not compile interpreter preview `diag` (exit code {code})."
        ));
    }
    if !built.is_file() {
        return Err("Cargo finished, but `diag` executable was not produced.".to_owned());
    }
    let _ = fs::write(&stamp_path, &expected_stamp);
    Ok(built)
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
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("nrg")
                || ext.eq_ignore_ascii_case("cdi")
                || ext.eq_ignore_ascii_case("iso")
        });
    if !ok_ext {
        return Err("Unsupported disc format. Choose a verified European Sega GT .nrg or .cdi image.".to_owned());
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

/// Ensures a coherent game binary matching the current launcher sources & selected disc
/// exists (compiling automatically if missing or outdated), then launches the game window.
pub fn prepare_and_spawn_game(
    disc: &Path,
    settings: &Settings,
    data_dir: &Path,
    mut on_line: impl FnMut(&str),
) -> Result<(PathBuf, std::process::Child), String> {
    validate_disc_path(disc)?;
    let (program, is_diag) = if settings.runtime_backend == "interpreter" {
        let diag = ensure_coherent_diag(data_dir, &mut on_line)?;
        (diag, true)
    } else {
        // Auto and Native modes always ensure the compiled AOT executable matches
        // both the current launcher sources and the selected disc (no-op if already built).
        run_prepare(disc, data_dir, &settings.ui_language, &mut on_line)?;
        let native = data_dir
            .join("cache")
            .join("native-build")
            .join("target")
            .join("release")
            .join(exe_name("segagt"));
        if !native.is_file() {
            return Err(format!(
                "Native build completed but {} was not found.",
                native.display()
            ));
        }
        (native, false)
    };
    spawn_resolved(&program, is_diag, disc, settings, data_dir)
}

fn spawn_resolved(
    program: &Path,
    is_diag: bool,
    disc: &Path,
    settings: &Settings,
    data_dir: &Path,
) -> Result<(PathBuf, std::process::Child), String> {
    let mut cmd = Command::new(program);
    let launcher_newer = match (
        fs::metadata(data_dir.join("settings.toml")).and_then(|m| m.modified()),
        fs::metadata(data_dir.join("game-settings.toml")).and_then(|m| m.modified()),
    ) {
        (Ok(lt), Ok(gt)) => lt > gt,
        (_, Err(_)) => true,
        _ => false,
    };
    cmd.env("RECOMPLAUNCHER_DATA", data_dir)
        .env("SEGAGT_RESOLUTION", &settings.game_resolution)
        .env("SEGAGT_SCREEN_MODE", &settings.screen_mode)
        .env("SEGAGT_RENDERER", &settings.renderer)
        .env("SEGAGT_INTERNAL_SCALE", &settings.internal_scale)
        .env("SEGAGT_UPSCALER", &settings.upscaler);
    if launcher_newer {
        cmd.env("SEGAGT_ENV_OVERRIDE", "1");
    }
    if is_diag {
        cmd.arg("--disc").arg(disc).arg("--window");
    } else {
        cmd.arg("--native-window").arg("--disc").arg(disc);
    }
    append_log(
        data_dir,
        &format!(
            "Launching {} ({}) with disc {}",
            program.display(),
            if is_diag {
                "interpreter window"
            } else {
                "native AOT window"
            },
            disc.display()
        ),
    );
    let child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", program.display()))?;
    Ok((program.to_path_buf(), child))
}

/// Launches the interactive game window (used by tests or direct fallback).
#[allow(dead_code)]
pub fn spawn_game(
    disc: &Path,
    settings: &Settings,
    data_dir: &Path,
) -> Result<(PathBuf, std::process::Child), String> {
    validate_disc_path(disc)?;
    let Some(backend) = resolve_play_backend(settings, data_dir) else {
        return Err(
            "No runnable game binary found (expected `diag` or `segagt`). Run Translate & Build."
                .to_owned(),
        );
    };
    spawn_resolved(&backend.program, backend.is_diag, disc, settings, data_dir)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_fingerprint_changes_when_runtime_source_changes() {
        let dir = std::env::temp_dir().join("curvafaro-fingerprint-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("RELEASE-ALLOWLIST.txt"),
            "Cargo.toml\nCargo.lock\nbuild.rs\nfunctions.extra\nRELEASE-ALLOWLIST.txt\nsrc/main.rs\n",
        )
        .unwrap();
        for f in ["Cargo.toml", "Cargo.lock", "build.rs", "functions.extra"] {
            fs::write(dir.join(f), f).unwrap();
        }
        fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        let fp1 = source_fingerprint(&dir).unwrap();
        let fp2 = source_fingerprint(&dir).unwrap();
        assert_eq!(fp1, fp2);

        fs::write(dir.join("src/main.rs"), "fn main() { /* v2 */ }").unwrap();
        let fp3 = source_fingerprint(&dir).unwrap();
        assert_ne!(fp1, fp3);
        let _ = fs::remove_dir_all(&dir);
    }
}
