//! Audits the ISO9660 data tree in the Sega GT NRG layout understood by the runtime.
//!
//! This utility is deliberately separate from runtime loading. It compares files inside
//! the data track; it does not prove that two images have matching TOCs, sessions, audio,
//! pregaps, boot behavior, or GD-ROM address layout.

#[path = "../disc.rs"]
mod disc;
#[path = "../sha256.rs"]
mod sha256;

use disc::Disc;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

const MAX_TOTAL_FILE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileFact {
    size: u32,
    sha256: String,
    is_dir: bool,
}

fn usage() -> &'static str {
    "Usage:\n  disc-audit inspect <image> [--extract <directory>] [--manifest <file>]\n  disc-audit compare <image-a> <image-b>"
}

fn safe_relative_path(path: &str) -> io::Result<PathBuf> {
    if path.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "control character in ISO path component",
        ));
    }
    let mut relative = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => {
                if part.to_string_lossy().contains(':') {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unsupported colon in ISO path component",
                    ));
                }
                relative.push(part);
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unsafe ISO path",
                ))
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "empty ISO path"));
    }
    Ok(relative)
}

fn create_extract_root(root: &Path) -> io::Result<()> {
    if let Some(parent) = root
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(root).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "extraction directory must not already exist",
            )
        } else {
            error
        }
    })
}

fn insert_fact(
    result: &mut BTreeMap<String, FileFact>,
    path: String,
    fact: FileFact,
) -> Result<(), String> {
    if result.contains_key(&path) {
        return Err(format!("duplicate ISO9660 path: {path}"));
    }
    result.insert(path, fact);
    Ok(())
}

fn facts(image: &str, extract_to: Option<&Path>) -> Result<BTreeMap<String, FileFact>, String> {
    let mut source = Disc::open(image).map_err(|error| format!("cannot open {image}: {error}"))?;
    let entries = source.list().map_err(|error| {
        format!(
            "cannot read ISO9660 tree in {image}: {error}; this tool currently supports the game's verified NRG 2336-byte data-track layout"
        )
    })?;
    let mut paths = BTreeSet::new();
    for entry in &entries {
        safe_relative_path(&entry.path).map_err(|error| format!("{}: {error}", entry.path))?;
        if !paths.insert(entry.path.as_str()) {
            return Err(format!("duplicate ISO9660 path: {}", entry.path));
        }
    }
    let total_file_bytes = entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .try_fold(0u64, |total, entry| {
            total.checked_add(u64::from(entry.size))
        })
        .ok_or_else(|| format!("total ISO file size overflow in {image}"))?;
    if total_file_bytes > MAX_TOTAL_FILE_BYTES {
        return Err(format!(
            "ISO file content exceeds the {MAX_TOTAL_FILE_BYTES}-byte per-image audit limit in {image}"
        ));
    }
    if let Some(root) = extract_to {
        create_extract_root(root).map_err(|error| {
            format!(
                "cannot prepare extraction directory {}: {error}",
                root.display()
            )
        })?;
    }
    let mut result = BTreeMap::new();
    let extraction = (|| {
        for entry in entries {
            let relative = safe_relative_path(&entry.path)
                .map_err(|error| format!("{}: {error}", entry.path))?;
            if entry.is_dir {
                if let Some(root) = extract_to {
                    fs::create_dir_all(root.join(&relative)).map_err(|error| {
                        format!("cannot create {}: {error}", root.join(&relative).display())
                    })?;
                }
                insert_fact(
                    &mut result,
                    entry.path,
                    FileFact {
                        size: 0,
                        sha256: String::new(),
                        is_dir: true,
                    },
                )?;
                continue;
            }
            let data = source
                .read_at(entry.lba, entry.size as usize)
                .map_err(|error| format!("cannot read {} from {image}: {error}", entry.path))?;
            let hash = sha256::sha256(&data);
            if let Some(root) = extract_to {
                let destination = root.join(&relative);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
                }
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destination)
                    .and_then(|mut file| std::io::Write::write_all(&mut file, &data))
                    .map_err(|error| format!("cannot write {}: {error}", destination.display()))?;
            }
            insert_fact(
                &mut result,
                entry.path,
                FileFact {
                    size: entry.size,
                    sha256: hash,
                    is_dir: false,
                },
            )?;
        }
        Ok::<(), String>(())
    })();
    if let Err(error) = extraction {
        if let Some(root) = extract_to {
            return Err(format!(
                "{error}; partial extraction may remain in {}",
                root.display()
            ));
        }
        return Err(error);
    }
    Ok(result)
}

fn render_manifest(facts: &BTreeMap<String, FileFact>) -> String {
    let mut out = String::from("path\ttype\tsize\tsha256\n");
    for (path, fact) in facts {
        let kind = if fact.is_dir { "dir" } else { "file" };
        out.push_str(&format!("{path}\t{kind}\t{}\t{}\n", fact.size, fact.sha256));
    }
    out
}

fn inspect(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err(usage().to_owned());
    }
    let image = &args[0];
    let mut extract_to: Option<PathBuf> = None;
    let mut manifest_path: Option<PathBuf> = None;
    let mut at = 1;
    while at < args.len() {
        let value = args.get(at + 1).ok_or_else(|| usage().to_owned())?;
        match args[at].as_str() {
            "--extract" => extract_to = Some(PathBuf::from(value)),
            "--manifest" => manifest_path = Some(PathBuf::from(value)),
            _ => return Err(usage().to_owned()),
        }
        at += 2;
    }
    let facts = facts(image, extract_to.as_deref())?;
    let manifest = render_manifest(&facts);
    if let Some(path) = manifest_path {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| std::io::Write::write_all(&mut file, manifest.as_bytes()))
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        println!("{} entries; manifest: {}", facts.len(), path.display());
    } else {
        print!("{manifest}");
    }
    if let Some(path) = extract_to {
        println!("extracted files to {}", path.display());
    }
    Ok(())
}

fn compare(a: &str, b: &str) -> Result<bool, String> {
    let left = facts(a, None)?;
    let right = facts(b, None)?;
    let mut same = true;
    for path in left
        .keys()
        .chain(right.keys())
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
    {
        match (left.get(&path), right.get(&path)) {
            (Some(x), Some(y)) if x == y => {}
            (Some(_), None) => {
                println!("only in A: {path}");
                same = false;
            }
            (None, Some(_)) => {
                println!("only in B: {path}");
                same = false;
            }
            (Some(x), Some(y)) => {
                println!(
                    "different: {path} (A {} bytes {}, B {} bytes {})",
                    x.size, x.sha256, y.size, y.sha256
                );
                same = false;
            }
            (None, None) => unreachable!(),
        }
    }
    if same {
        println!("internal ISO9660 paths, sizes, and file hashes match");
        println!("This does not establish matching tracks, sessions, audio, pregaps, or runtime compatibility.");
    } else {
        println!("internal ISO9660 contents differ");
    }
    Ok(same)
}

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("inspect") => inspect(&args[1..]).map(|()| true),
        Some("compare") if args.len() == 3 => compare(&args[1], &args[2]),
        _ => Err(usage().to_owned()),
    }
}

fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(error) => {
            eprintln!("disc-audit: {error}");
            std::process::exit(2);
        }
    }
}
