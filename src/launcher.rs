//! Stages an SDK build locally without shipping any translated game code.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const RELEASE_FILES: &str = include_str!("../RELEASE-ALLOWLIST.txt");
const MAX_FUNCTIONS: usize = 4000;

fn source_files() -> impl Iterator<Item = &'static str> {
    RELEASE_FILES.lines().filter(|name| {
        matches!(
            *name,
            "Cargo.toml" | "Cargo.lock" | "build.rs" | "functions.extra" | "RELEASE-ALLOWLIST.txt"
        ) || (name.starts_with("src/") && !name.starts_with("src/gen/") && name.ends_with(".rs"))
    })
}

fn source_contents(package: &Path) -> io::Result<Vec<(&'static str, Vec<u8>)>> {
    source_files()
        .map(|name| Ok((name, fs::read(package.join(name))?)))
        .collect()
}

fn package_root() -> io::Result<PathBuf> {
    env::current_exe()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::other("The launcher is not inside the portable ZIP folder."))
}

fn workspace() -> PathBuf {
    crate::data_dir().join("cache").join("native-build")
}

fn binary(root: &Path) -> PathBuf {
    root.join("target").join("release").join("segagt.exe")
}

fn identity(program: &crate::verify::Program, sources: &[(&str, Vec<u8>)]) -> String {
    let source_hashes: Vec<_> = sources
        .iter()
        .map(|(name, bytes)| format!("{name}:{}", crate::sha256::sha256(bytes)))
        .collect();
    format!(
        "{}\n{}\n{}\n",
        program.sha256,
        program.layout_sha256,
        crate::sha256::sha256(source_hashes.join("\n").as_bytes())
    )
}

fn check_copy(disc: &str) -> Result<crate::verify::Program, String> {
    let path = Path::new(disc);
    let supported = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("nrg"));
    if supported {
        if let Ok(program) = crate::verify::load(disc) {
            if program.is_known() {
                return Ok(program);
            }
        }
    }
    Err("wrong-input game Choose your own verified European Sega GT .nrg disc image. GDI and CHD are not supported yet.".to_owned())
}

pub fn prepare(disc: &str) -> Result<(), String> {
    println!("progress 0.1 Checking your copy");
    let program = check_copy(disc)?;
    let package = package_root().map_err(|e| e.to_string())?;
    let sources = source_contents(&package)
        .map_err(|e| format!("Portable ZIP source files are missing: {e}"))?;
    let expected = identity(&program, &sources);
    let root = workspace();
    let done = root.join("prepare.done");
    if binary(&root).is_file() && fs::read_to_string(&done).is_ok_and(|stamp| stamp == expected) {
        println!("progress 1 Already built");
        return Ok(());
    }

    println!("progress 0.2 Preparing the local build");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    remove_if_present(&done)?;
    for (name, bytes) in sources {
        let path = root.join(name);
        if fs::read(&path).is_ok_and(|old| old == bytes) {
            continue;
        }
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(path, bytes).map_err(|e| e.to_string())?;
    }

    println!("progress 0.3 Translating the disc locally");
    let src = root.join("src");
    let stamp = src.join("gen").join("stamp.txt");
    remove_if_present(&stamp)?;
    crate::translate(
        disc,
        src.to_str().ok_or("The build path is not valid UTF-8.")?,
        MAX_FUNCTIONS,
        None,
    );
    if fs::read_to_string(&stamp).ok().as_deref().map(str::trim) != Some(program.sha256.as_str())
        || !src.join("gen").join("generated.rs").is_file()
    {
        return Err(
            "The translation did not finish. Check the setup log and try again.".to_owned(),
        );
    }

    println!("progress 0.6 Building the native game with Rust");
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let status = Command::new("cargo")
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .args(["build", "--release", "--locked", "--offline"])
        .status()
        .map_err(|e| format!("Could not start Cargo: {e}. Install stable Rust and the Windows linker, then run Easy Setup again."))?;
    if !status.success() || !binary(&root).is_file() {
        return Err("The local Rust build failed. Check the setup log for details.".to_owned());
    }
    fs::write(done, expected).map_err(|e| e.to_string())?;
    println!("progress 1 Ready");
    Ok(())
}

pub fn start(disc: &str) -> Result<(), String> {
    let program = check_copy(disc)?;
    let package = package_root().map_err(|e| e.to_string())?;
    let sources = source_contents(&package).map_err(|e| e.to_string())?;
    let root = workspace();
    let expected = identity(&program, &sources);
    if !binary(&root).is_file()
        || !fs::read_to_string(root.join("prepare.done")).is_ok_and(|stamp| stamp == expected)
    {
        return Err(
            "The native build for this copy is missing or outdated. Run Easy Setup first."
                .to_owned(),
        );
    }
    let status = Command::new(binary(&root))
        .args(["--native-window", "--disc", disc])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("The native preview stopped with {status}."))
    }
}

fn remove_if_present(file: &Path) -> Result<(), String> {
    match fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot clear the old build status: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_accepts_no_unverified_or_alternate_disc() {
        assert!(check_copy("missing.nrg")
            .err()
            .unwrap()
            .starts_with("wrong-input game "));
        assert!(check_copy("dummy.chd")
            .err()
            .unwrap()
            .contains("not supported"));
    }

    #[test]
    fn bundle_contains_rust_sources_but_no_translated_game() {
        let files = source_files().collect::<Vec<_>>();
        assert!(files.contains(&"src/main.rs"));
        assert!(files.contains(&"src/gen.rs"));
        assert!(files.contains(&"functions.extra"));
        assert!(!files.iter().any(|name| name.starts_with("src/gen/")));
    }
}
