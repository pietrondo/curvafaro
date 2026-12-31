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
        let sha = temp_dir.join("rustup-init.exe.sha256");
        let url =
            "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe";
        on_line("progress 0 0/5 Downloading portable Rust toolchain (~250 MB, no admin rights)");
        download_verified(url, &installer, &sha)?;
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
        let installer = temp_dir.join("rustup-init");
        let sha = temp_dir.join("rustup-init.sha256");
        let url =
            "https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init";
        on_line("progress 0 0/5 Downloading portable Rust toolchain (~250 MB, no admin rights)");
        download_verified(url, &installer, &sha)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&installer, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Cannot make rustup-init executable: {e}"))?;
        }
        on_line("progress 0 0/5 Installing portable Rust toolchain (Linux/Unix)");
        let status = Command::new(&installer)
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
            .map_err(|e| format!("Could not start rustup-init: {e}"))?;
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

fn parse_sha256(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?;
    (token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| token.to_ascii_lowercase())
}

fn checksum_matches(expected: &str, actual: &str) -> bool {
    expected.eq_ignore_ascii_case(actual.trim())
}

fn file_sha256(path: &Path) -> Result<String, String> {
    if cfg!(windows) {
        let path_str = path
            .to_str()
            .ok_or_else(|| "Toolchain path is not valid UTF-8.".to_owned())?;
        let escaped = path_str.replace('\'', "''");
        let script = format!("(Get-FileHash -Algorithm SHA256 -LiteralPath '{escaped}').Hash");
        let output = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .map_err(|e| format!("Could not start PowerShell to hash Rust toolchain: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "Failed to hash {}: {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_ascii_lowercase())
    } else {
        let output = Command::new("sha256sum")
            .arg(path)
            .output()
            .map_err(|e| format!("Could not start sha256sum to hash Rust toolchain: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "Failed to hash {}: {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let hex = text.split_whitespace().next().unwrap_or("");
        parse_sha256(hex).ok_or_else(|| format!("Could not parse sha256sum for {}", path.display()))
    }
}

fn download_verified(url: &str, dest: &Path, sha_dest: &Path) -> Result<(), String> {
    download_to_file(url, dest)?;
    let sha_url = format!("{url}.sha256");
    if let Err(error) = download_to_file(&sha_url, sha_dest) {
        let _ = std::fs::remove_file(dest);
        return Err(format!("Cannot download installer checksum {sha_url}: {error}"));
    }
    let expected = std::fs::read_to_string(sha_dest)
        .ok()
        .and_then(|text| parse_sha256(&text));
    let _ = std::fs::remove_file(sha_dest);
    let Some(expected) = expected else {
        let _ = std::fs::remove_file(dest);
        return Err(format!("Invalid Rust toolchain checksum from {sha_url}."));
    };
    let actual = file_sha256(dest)?;
    if !checksum_matches(&expected, &actual) {
        let _ = std::fs::remove_file(dest);
        return Err(format!(
            "Downloaded Rust toolchain failed SHA-256 verification (expected {expected}, got {actual})."
        ));
    }
    Ok(())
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
    fn installer_checksum_parsing_and_comparison_reject_bad_values() {
        assert_eq!(
            parse_sha256("0dc87b5146cae6cc2f7dd73ba0c44d5937cdbb50b3937d6a5bb3b9a8f303876b\n"),
            Some("0dc87b5146cae6cc2f7dd73ba0c44d5937cdbb50b3937d6a5bb3b9a8f303876b".to_owned())
        );
        assert_eq!(
            parse_sha256("dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 *./rustup-init"),
            Some("dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13".to_owned())
        );
        assert!(parse_sha256("not-a-hash").is_none());
        assert!(checksum_matches("ABC", "abc"));
        assert!(!checksum_matches("abc", "abd"));
    }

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
