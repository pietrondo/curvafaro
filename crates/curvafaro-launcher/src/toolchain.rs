//! Portable Rust toolchain discovery and automatic zero-prerequisite installation.
//!
//! Curvafaro translates the player's own Sega GT disc locally into Rust source and
//! compiles a native x86-64 executable. If Rust (`cargo`) is not already installed
//! on the machine, this module downloads and installs a self-contained portable
//! toolchain under `{data}/toolchain/` (`CARGO_HOME` / `RUSTUP_HOME`, no admin
//! rights, no system PATH changes). On Windows it selects `x86_64-pc-windows-gnu`,
//! which bundles its own MinGW linker so Visual Studio Build Tools are not required.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_owned()
    }
}

pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join("toolchain")
}

pub fn cargo_home(data_dir: &Path) -> PathBuf {
    root(data_dir).join("cargo")
}

pub fn rustup_home(data_dir: &Path) -> PathBuf {
    root(data_dir).join("rustup")
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let bin = exe_name(name);
    std::env::split_paths(&path)
        .map(|dir| dir.join(&bin))
        .find(|candidate| candidate.is_file())
}

fn home_dir() -> Option<PathBuf> {
    ["USERPROFILE", "HOME"]
        .into_iter()
        .find_map(|key| std::env::var_os(key))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Locates an existing `cargo` binary (portable `{data}/toolchain` first, then system).
pub fn find_cargo(data_dir: &Path) -> Option<PathBuf> {
    let portable = cargo_home(data_dir).join("bin").join(exe_name("cargo"));
    if portable.is_file() {
        return Some(portable);
    }
    if let Some(env_cargo) = std::env::var_os("CARGO").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(env_cargo);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(home) = home_dir() {
        let user_cargo = home.join(".cargo").join("bin").join(exe_name("cargo"));
        if user_cargo.is_file() {
            return Some(user_cargo);
        }
    }
    which("cargo")
}

/// Configures a subprocess (`cargo` or `segagt --launcher-prepare`) so it uses the
/// resolved `cargo` binary and, when portable, its isolated `CARGO_HOME` / `RUSTUP_HOME` / `PATH`.
pub fn configure_command(cmd: &mut Command, cargo: &Path, data_dir: &Path) {
    cmd.env("CARGO", cargo);
    if cargo.starts_with(root(data_dir)) {
        let ch = cargo_home(data_dir);
        let rh = rustup_home(data_dir);
        cmd.env("CARGO_HOME", &ch).env("RUSTUP_HOME", &rh);
        let bin_dir = ch.join("bin");
        let mut new_path = OsString::from(bin_dir.as_os_str());
        if let Some(existing) = std::env::var_os("PATH") {
            let sep = if cfg!(windows) { ";" } else { ":" };
            new_path.push(sep);
            new_path.push(existing);
        }
        cmd.env("PATH", new_path);
    }
}

/// Returns an existing `cargo` binary or, when `allow_install` is true, installs a
/// self-contained portable Rust toolchain inside `{data}/toolchain/`.
pub fn ensure_cargo(
    data_dir: &Path,
    allow_install: bool,
    on_line: &mut dyn FnMut(&str),
) -> Result<PathBuf, String> {
    if let Some(existing) = find_cargo(data_dir) {
        return Ok(existing);
    }
    if !allow_install {
        return Err(
            "Rust (cargo) is not installed on this machine. Enable 'Install the Rust toolchain' in Easy Setup (or pass --install-rust), or install Rust from https://rustup.rs."
                .to_owned(),
        );
    }
    install_portable(data_dir, on_line)
}

fn install_portable(data_dir: &Path, on_line: &mut dyn FnMut(&str)) -> Result<PathBuf, String> {
    let ch = cargo_home(data_dir);
    let rh = rustup_home(data_dir);
    std::fs::create_dir_all(&ch).map_err(|e| format!("Cannot create {}: {e}", ch.display()))?;
    std::fs::create_dir_all(&rh).map_err(|e| format!("Cannot create {}: {e}", rh.display()))?;

    let temp_dir = data_dir.join("cache").join("toolchain-download");
    std::fs::create_dir_all(&temp_dir)
        .map_err(|e| format!("Cannot create {}: {e}", temp_dir.display()))?;

    if cfg!(windows) {
        let installer = temp_dir.join("rustup-init.exe");
        let url =
            "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe";
        on_line("progress 0 0/5 Downloading portable Rust toolchain (~250 MB, no admin rights)");
        download_to_file(url, &installer)?;
        on_line("progress 0 0/5 Installing portable Rust toolchain (x86_64-pc-windows-gnu)");
        let status = Command::new(&installer)
            .args([
                "-y",
                "--profile",
                "minimal",
                "--default-toolchain",
                "stable",
                "--default-host",
                "x86_64-pc-windows-gnu",
                "--no-modify-path",
            ])
            .env("CARGO_HOME", &ch)
            .env("RUSTUP_HOME", &rh)
            .status()
            .map_err(|e| format!("Could not start rustup-init.exe: {e}"))?;
        let _ = std::fs::remove_file(&installer);
        if !status.success() {
            return Err(format!(
                "Portable Rust toolchain installer failed with exit status {status}."
            ));
        }
    } else {
        let installer = temp_dir.join("rustup-init.sh");
        let url = "https://sh.rustup.rs";
        on_line("progress 0 0/5 Downloading portable Rust toolchain (~250 MB, no admin rights)");
        download_to_file(url, &installer)?;
        on_line("progress 0 0/5 Installing portable Rust toolchain (Linux/Unix)");
        let status = Command::new("sh")
            .arg(&installer)
            .args([
                "-y",
                "--profile",
                "minimal",
                "--default-toolchain",
                "stable",
                "--no-modify-path",
            ])
            .env("CARGO_HOME", &ch)
            .env("RUSTUP_HOME", &rh)
            .status()
            .map_err(|e| format!("Could not start rustup-init.sh: {e}"))?;
        let _ = std::fs::remove_file(&installer);
        if !status.success() {
            return Err(format!(
                "Portable Rust toolchain installer failed with exit status {status}."
            ));
        }
    }

    find_cargo(data_dir).ok_or_else(|| {
        format!(
            "Portable Rust installation finished, but cargo was not found under {}.",
            ch.display()
        )
    })
}

fn download_to_file(url: &str, dest: &Path) -> Result<(), String> {
    if cfg!(windows) {
        let dest_str = dest
            .to_str()
            .ok_or_else(|| "Toolchain destination path is not valid UTF-8.".to_owned())?;
        let escaped_dest = dest_str.replace('\'', "''");
        let script = format!(
            "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             (New-Object Net.WebClient).DownloadFile('{url}', '{escaped_dest}')"
        );
        let output = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .map_err(|e| format!("Could not start PowerShell to download Rust toolchain: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to download {url}: {}", err.trim()));
        }
    } else {
        let output = Command::new("curl")
            .args(["-sSfL", "-o"])
            .arg(dest)
            .arg(url)
            .output()
            .map_err(|e| format!("Could not start curl to download Rust toolchain: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("Failed to download {url}: {}", err.trim()));
        }
    }
    if !dest.is_file() {
        return Err(format!("Download did not produce {}.", dest.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_toolchain_paths_stay_inside_data_dir() {
        let data = PathBuf::from("/tmp/curvafaro-test-data");
        assert_eq!(root(&data), data.join("toolchain"));
        assert_eq!(cargo_home(&data), data.join("toolchain").join("cargo"));
        assert_eq!(rustup_home(&data), data.join("toolchain").join("rustup"));
    }

    #[test]
    fn find_cargo_prefers_portable_toolchain_over_system() {
        let data = std::env::temp_dir().join("curvafaro-toolchain-find-test");
        let _ = std::fs::remove_dir_all(&data);
        let bin = cargo_home(&data).join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake = bin.join(exe_name("cargo"));
        std::fs::write(&fake, b"stub").unwrap();

        let found = find_cargo(&data).unwrap();
        assert_eq!(found, fake);
        let _ = std::fs::remove_dir_all(&data);
    }
}
