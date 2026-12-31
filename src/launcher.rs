//! Stages an SDK build locally without shipping any translated game code.

use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

const RELEASE_FILES: &str = include_str!("../RELEASE-ALLOWLIST.txt");
const MAX_FUNCTIONS: usize = 25000;
const CARGO_POLL: Duration = Duration::from_millis(250);
const STATUS_HEARTBEAT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
enum Language {
    English,
    Italian,
}

impl Language {
    fn from_env() -> Self {
        ["SEGAGT_SETUP_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|key| env::var(key).ok().filter(|value| !value.trim().is_empty()))
            .map_or(Self::English, |value| Self::from_locale(&value))
    }

    fn from_locale(value: &str) -> Self {
        let language = value.trim().split(['-', '_', '.', '@']).next();
        if language.is_some_and(|lang| lang.eq_ignore_ascii_case("it")) {
            Self::Italian
        } else {
            Self::English
        }
    }

    fn text(self, en: &'static str, it: &'static str) -> &'static str {
        match self {
            Self::English => en,
            Self::Italian => it,
        }
    }
}

#[derive(Clone, Copy)]
enum SetupStage {
    Verify,
    Stage,
    Translate,
    Compile,
    Finalize,
    AlreadyBuilt,
    Ready,
}

impl SetupStage {
    fn line(self, lang: Language, elapsed: Option<Duration>) -> String {
        let (step, en, it) = match self {
            Self::Verify => (1, "Checking your copy", "Controllo della copia"),
            Self::Stage => (
                2,
                "Preparing the local build",
                "Preparazione della build locale",
            ),
            Self::Translate => (
                3,
                "Translating the disc locally",
                "Traduzione locale del disco",
            ),
            Self::Compile => (
                4,
                "Build with Rust in progress",
                "Compilazione con Rust in corso",
            ),
            Self::Finalize => (
                5,
                "Verifying the executable and saving setup",
                "Verifica dell'eseguibile e salvataggio",
            ),
            // Preserve the SDK's documented cached-build completion line.
            Self::AlreadyBuilt => return "progress 1 Already built".to_owned(),
            Self::Ready => return format!("progress 1 {}", lang.text("Ready", "Pronto")),
        };
        // RecompLauncher displays a moving indicator at zero and hides the
        // percentage. The stage number is not a percentage or an estimate.
        let mut line = format!("progress 0 {step}/5 {}", lang.text(en, it));
        if let (Self::Compile, Some(elapsed)) = (self, elapsed) {
            let secs = elapsed.as_secs();
            line.push_str(&format!(
                " ({lang} {}:{:02})",
                secs / 60,
                secs % 60,
                lang = lang.text("elapsed:", "trascorsi:")
            ));
        }
        line
    }
}

fn report(stage: SetupStage, lang: Language, elapsed: Option<Duration>) {
    println!("{}", stage.line(lang, elapsed));
    let _ = io::stdout().flush();
}

fn run_cargo(root: &Path, lang: Language) -> Result<ExitStatus, String> {
    let cargo_bin = env::var_os("CARGO")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cargo".into());
    let mut child = Command::new(cargo_bin)
        .current_dir(root)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env("RUSTFLAGS", "-Awarnings")
        .args(["build", "--release", "--bin", "segagt", "--offline"])
        .spawn()
        .map_err(|error| {
            let reason = lang.text(
                "Could not start Cargo. Install stable Rust and the Windows linker, then run Easy Setup again.",
                "Impossibile avviare Cargo. Installa Rust stabile e il linker Windows, poi riprova Easy Setup.",
            );
            format!("{reason} ({error})")
        })?;
    let start = Instant::now();
    let mut next = STATUS_HEARTBEAT;
    report(SetupStage::Compile, lang, None);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} ({error})",
                    lang.text(
                        "Could not check the Rust build.",
                        "Impossibile verificare lo stato della compilazione Rust."
                    )
                ));
            }
        }
        let elapsed = start.elapsed();
        if elapsed >= next {
            report(SetupStage::Compile, lang, Some(elapsed));
            next = elapsed + STATUS_HEARTBEAT;
        }
        thread::sleep(CARGO_POLL);
    }
}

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
        .map(|name| {
            let path = package.join(name);
            fs::read(&path).map(|bytes| (name, bytes)).map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", path.display()))
            })
        })
        .collect()
}

fn is_package_root(path: &Path) -> bool {
    [
        "Cargo.toml",
        "src/main.rs",
        "RELEASE-ALLOWLIST.txt",
        "functions.extra",
    ]
    .into_iter()
    .all(|relative| path.join(relative).is_file())
}

fn package_root() -> io::Result<PathBuf> {
    let configured = env::var_os("SEGAGT_PACKAGE_ROOT").map(PathBuf::from);
    if let Some(path) = configured.as_ref().filter(|path| is_package_root(path)) {
        return Ok(path.clone());
    }

    let mut searched = Vec::new();
    if let Some(path) = configured {
        searched.push(path);
    }
    if let Ok(executable) = env::current_exe() {
        if let Some(directory) = executable.parent() {
            for ancestor in directory.ancestors() {
                if is_package_root(ancestor) {
                    return Ok(ancestor.to_path_buf());
                }
                if !searched.iter().any(|path| path == ancestor) {
                    searched.push(ancestor.to_path_buf());
                }
            }
        }
    }
    if let Ok(directory) = env::current_dir() {
        for ancestor in directory.ancestors() {
            if is_package_root(ancestor) {
                return Ok(ancestor.to_path_buf());
            }
            if !searched.iter().any(|path| path == ancestor) {
                searched.push(ancestor.to_path_buf());
            }
        }
    }

    Err(io::Error::other(format!(
        "Curvafaro source package root not found; searched: {}",
        if searched.is_empty() {
            "<no accessible locations>".to_owned()
        } else {
            searched
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        },
    )))
}

fn workspace() -> PathBuf {
    crate::data_dir().join("cache").join("native-build")
}

fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest.to_owned());
        }
    }
    path
}

fn normalize_build_root(root: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(root)
        .map(strip_verbatim_prefix)
        .map_err(|e| e.to_string())
}

fn binary(root: &Path) -> PathBuf {
    let exe = if cfg!(windows) { "segagt.exe" } else { "segagt" };
    root.join("target").join("release").join(exe)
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
        .is_some_and(|ext| ext.eq_ignore_ascii_case("nrg") || ext.eq_ignore_ascii_case("cdi"));
    if supported {
        if let Ok(program) = crate::verify::load(disc) {
            if program.is_known() {
                return Ok(program);
            }
        }
    }
    Err("wrong-input game Choose your own verified European Sega GT .nrg or .cdi disc image (Sega GT.nrg or Sega GT (Europe)[DCP].cdi). GDI and CHD are not supported yet.".to_owned())
}

fn is_core_source(name: &str) -> bool {
    name.starts_with("src/dc/")
        || name.starts_with("src/sh4/")
        || matches!(name, "src/disc.rs" | "src/sha256.rs")
}

fn translation_identity(program: &crate::verify::Program, sources: &[(&str, Vec<u8>)]) -> String {
    let relevant: Vec<_> = sources
        .iter()
        .filter(|(name, _)| {
            matches!(*name, "functions.extra" | "src/main.rs") || name.starts_with("src/sh4/")
        })
        .map(|(name, bytes)| format!("{name}:{}", crate::sha256::sha256(bytes)))
        .collect();
    format!(
        "v2-split-crates\n{}\n{}\n{}\n",
        program.sha256,
        program.layout_sha256,
        crate::sha256::sha256(relevant.join("\n").as_bytes())
    )
}

fn write_if_changed_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if fs::read(path).ok().as_deref() == Some(bytes) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, bytes).map_err(|e| e.to_string())
}

fn build_workspace_manifest(num_crates: usize) -> String {
    let mut out = String::new();
    out.push_str("[workspace]\nresolver = \"2\"\nmembers = [\n    \"core\",\n");
    for i in 0..num_crates {
        out.push_str(&format!("    \"gen_crates/part_{i:03}\",\n"));
    }
    out.push_str("    \".\",\n]\n\n");
    out.push_str(
        "[package]\n\
         name = \"segagt-recomp\"\n\
         version = \"0.1.0\"\n\
         edition = \"2021\"\n\
         license = \"GPL-2.0-or-later\"\n\n\
         [[bin]]\n\
         name = \"segagt\"\n\
         path = \"src/main.rs\"\n\n\
         [features]\n\
         default = [\"split-gen\"]\n\
         split-gen = []\n\n\
         [dependencies]\n\
         segagt-core = { path = \"core\" }\n",
    );
    for i in 0..num_crates {
        out.push_str(&format!(
            "part_{i:03} = {{ path = \"gen_crates/part_{i:03}\" }}\n"
        ));
    }
    out.push_str(
        "\n[profile.release]\n\
         opt-level = 1\n\
         debug = false\n\
         codegen-units = 16\n\
         panic = \"abort\"\n\n\
         [profile.release.package.segagt-core]\n\
         opt-level = 3\n\n\
         [profile.release.package.segagt-recomp]\n\
         opt-level = 3\n",
    );
    out
}

pub fn prepare(disc: &str) -> Result<(), String> {
    let lang = Language::from_env();
    report(SetupStage::Verify, lang, None);
    let program = check_copy(disc)?;
    let package = package_root().map_err(|e| e.to_string())?;
    let sources = source_contents(&package).map_err(|error| {
        format!(
            "Portable ZIP source files are missing from {}: {error}",
            package.display()
        )
    })?;
    let expected = identity(&program, &sources);
    let expected_translation = translation_identity(&program, &sources);
    let root = workspace();
    let done = root.join("prepare.done");
    if binary(&root).is_file() && fs::read_to_string(&done).is_ok_and(|stamp| stamp == expected) {
        report(SetupStage::AlreadyBuilt, lang, None);
        return Ok(());
    }

    report(SetupStage::Stage, lang, None);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    remove_if_present(&done)?;

    // Stage segagt-core crate (only writes changed files so Cargo preserves cached .rlibs).
    let core_dir = root.join("core");
    let core_manifest = "[package]\nname = \"segagt-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[features]\ndefault = [\"split-gen\"]\nsplit-gen = []\n";
    let core_lib = "#![allow(dead_code, unused_imports, unused_mut, unused_parens, unreachable_code, unreachable_patterns, unused_variables)]\npub mod dc;\npub mod disc;\npub mod sh4;\npub mod sha256;\n";
    write_if_changed_bytes(&core_dir.join("Cargo.toml"), core_manifest.as_bytes())?;
    write_if_changed_bytes(&core_dir.join("src").join("lib.rs"), core_lib.as_bytes())?;

    for (name, bytes) in &sources {
        if *name == "Cargo.toml" || *name == "Cargo.lock" {
            continue;
        }
        if is_core_source(name) {
            write_if_changed_bytes(&core_dir.join(name), bytes)?;
        } else {
            write_if_changed_bytes(&root.join(name), bytes)?;
        }
    }

    // Translate into 32 parallel library crates only when disc, functions.extra, or sh4/ changed.
    let gen_dir = root.join("src").join("gen");
    let stamp = gen_dir.join("stamp.txt");
    let trans_stamp = root.join("gen_crates").join("translation.stamp");
    let count_file = root.join("gen_crates").join("crate_count.txt");
    let cached_crates = fs::read_to_string(&trans_stamp)
        .ok()
        .filter(|s| s == &expected_translation)
        .and_then(|_| fs::read_to_string(&count_file).ok())
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&n| n > 0 && gen_dir.join("generated.rs").is_file() && stamp.is_file());

    let num_crates = if let Some(n) = cached_crates {
        n
    } else {
        report(SetupStage::Translate, lang, None);
        remove_if_present(&stamp)?;
        let n = crate::translate_crates(disc, &root, MAX_FUNCTIONS, None)?;
        if fs::read_to_string(&stamp).ok().as_deref().map(str::trim) != Some(program.sha256.as_str())
            || !gen_dir.join("generated.rs").is_file()
        {
            return Err(
                "The translation did not finish. Check the setup log and try again.".to_owned(),
            );
        }
        write_if_changed_bytes(&count_file, n.to_string().as_bytes())?;
        write_if_changed_bytes(&trans_stamp, expected_translation.as_bytes())?;
        n
    };

    let workspace_toml = build_workspace_manifest(num_crates);
    let manifest_path = root.join("Cargo.toml");
    if fs::read_to_string(&manifest_path).ok().as_deref() != Some(workspace_toml.as_str()) {
        remove_if_present(&root.join("Cargo.lock"))?;
        fs::write(&manifest_path, workspace_toml).map_err(|e| e.to_string())?;
    }

    let root = normalize_build_root(&root)?;
    let status = run_cargo(&root, lang)?;
    if !status.success() {
        let reason = lang.text(
            "The local Rust build failed. Check the setup log for details.",
            "La compilazione Rust non è riuscita. Controlla il registro di Easy Setup.",
        );
        return Err(format!("{reason} ({status})"));
    }
    report(SetupStage::Finalize, lang, None);
    if !binary(&root).is_file() {
        return Err(lang.text(
            "Cargo finished, but the game executable is missing. Check the setup log.",
            "Cargo ha terminato, ma manca l'eseguibile del gioco. Controlla il registro di Easy Setup.",
        ).to_owned());
    }
    fs::write(done, expected).map_err(|e| e.to_string())?;
    report(SetupStage::Ready, lang, None);
    Ok(())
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
    fn every_active_setup_stage_is_indeterminate() {
        let stages = [
            SetupStage::Verify,
            SetupStage::Stage,
            SetupStage::Translate,
            SetupStage::Compile,
            SetupStage::Finalize,
        ];
        for (i, stage) in stages.into_iter().enumerate() {
            for lang in [Language::English, Language::Italian] {
                assert!(stage
                    .line(lang, None)
                    .starts_with(&format!("progress 0 {}/5 ", i + 1)));
            }
        }
    }

    #[test]
    fn cargo_reports_only_elapsed_time_not_percent_or_remaining_time() {
        assert_eq!(
            SetupStage::Compile.line(Language::English, Some(Duration::from_secs(125))),
            "progress 0 4/5 Build with Rust in progress (elapsed: 2:05)"
        );
        assert_eq!(
            SetupStage::Compile.line(Language::Italian, Some(Duration::from_secs(7))),
            "progress 0 4/5 Compilazione con Rust in corso (trascorsi: 0:07)"
        );
    }

    #[test]
    fn setup_reports_done_only_at_verified_success_or_cache_hit() {
        assert_eq!(
            SetupStage::AlreadyBuilt.line(Language::Italian, None),
            "progress 1 Already built"
        );
        assert_eq!(
            SetupStage::Ready.line(Language::English, None),
            "progress 1 Ready"
        );
        assert_eq!(
            SetupStage::Ready.line(Language::Italian, None),
            "progress 1 Pronto"
        );
    }

    #[test]
    fn locale_uses_italian_when_requested_and_falls_back_to_english() {
        for value in ["it", "it_IT.UTF-8", "IT-it"] {
            assert_eq!(Language::from_locale(value).text("en", "it"), "it");
        }
        for value in ["", "C", "en_US.UTF-8", "itinerary"] {
            assert_eq!(Language::from_locale(value).text("en", "it"), "en");
        }
    }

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

    #[test]
    fn translation_identity_changes_when_main_seed_logic_changes() {
        let program = crate::verify::Program {
            data: Vec::new(),
            sha256: "disc-hash".to_owned(),
            layout_sha256: "layout-hash".to_owned(),
            revision: "test".to_owned(),
        };
        let sources = vec![
            ("functions.extra", b"seeds".to_vec()),
            ("src/main.rs", b"fn seeds_v1() {}".to_vec()),
        ];
        let first = translation_identity(&program, &sources);
        let changed = vec![
            ("functions.extra", b"seeds".to_vec()),
            ("src/main.rs", b"fn seeds_v2() {}".to_vec()),
        ];
        assert_ne!(first, translation_identity(&program, &changed));
    }

    #[cfg(windows)]
    #[test]
    fn windows_build_root_drops_verbatim_prefix_for_mingw_ld() {
        let path = PathBuf::from(
            r"\\?\C:\Users\Alice\AppData\Roaming\curvafaro\cache\native-build",
        );
        assert_eq!(
            strip_verbatim_prefix(path),
            PathBuf::from(r"C:\Users\Alice\AppData\Roaming\curvafaro\cache\native-build")
        );
        let unc = PathBuf::from(r"\\?\UNC\server\share\curvafaro");
        assert_eq!(strip_verbatim_prefix(unc), PathBuf::from(r"\\server\share\curvafaro"));
    }

    #[test]
    fn binary_name_matches_target_platform() {
        let path = binary(Path::new("native-build"));
        let expected = if cfg!(windows) { "segagt.exe" } else { "segagt" };
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(expected));
    }

    #[test]
    fn split_workspace_manifest_wires_core_and_parallel_part_crates() {
        let toml = build_workspace_manifest(4);
        assert!(toml.contains("\"core\""));
        assert!(toml.contains("\"gen_crates/part_000\""));
        assert!(toml.contains("\"gen_crates/part_003\""));
        assert!(toml.contains("default = [\"split-gen\"]"));
        assert!(toml.contains("segagt-core = { path = \"core\" }"));
        assert!(is_core_source("src/dc/cpu.rs"));
        assert!(is_core_source("src/sh4/emit.rs"));
        assert!(!is_core_source("src/gpu/d3d11.rs"));
        assert!(!is_core_source("src/settings.rs"));
    }
}
