use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

type Geometry = (u64, u64, u32);

fn geometry_cache() -> &'static Mutex<HashMap<String, Geometry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Geometry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn geometry_cache_file() -> Option<PathBuf> {
    for key in ["RECOMPLAUNCHER_DATA", "SEGAGT_DATA"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value).join("cache").join("disc-geometry.tsv"));
            }
        }
    }
    Some(PathBuf::from("recompdata").join("cache").join("disc-geometry.tsv"))
}

fn parse_geometry_line(line: &str) -> Option<(String, Geometry)> {
    let mut parts = line.split('\t');
    let key = parts.next()?.to_owned();
    let sector_size = parts.next()?.parse().ok()?;
    let base_data_off = parts.next()?.parse().ok()?;
    let base_lba = parts.next()?.parse().ok()?;
    Some((key, (sector_size, base_data_off, base_lba)))
}

fn load_cached_geometry(key: &str) -> Option<Geometry> {
    if let Some(found) = geometry_cache().lock().ok()?.get(key).copied() {
        return Some(found);
    }
    let path = geometry_cache_file()?;
    let text = std::fs::read_to_string(path).ok()?;
    let found = text
        .lines()
        .filter_map(parse_geometry_line)
        .find(|(line_key, _)| line_key == key)
        .map(|(_, geometry)| geometry)?;
    geometry_cache()
        .lock()
        .ok()?
        .insert(key.to_owned(), found);
    Some(found)
}

fn save_cached_geometry(key: &str, geometry: Geometry) {
    if let Ok(mut cache) = geometry_cache().lock() {
        cache.insert(key.to_owned(), geometry);
    }
    let Some(path) = geometry_cache_file() else {
        return;
    };
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .map(|text| {
            text.lines()
                .filter(|line| parse_geometry_line(line).is_some_and(|(k, _)| k != key))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    lines.push(format!(
        "{key}\t{}\t{}\t{}",
        geometry.0, geometry.1, geometry.2
    ));
    if lines.len() > 16 {
        lines.drain(..lines.len() - 16);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}

pub const SECTOR_SIZE: u64 = 2336;
pub const DATA_OFFSET: u64 = 8;
pub const DATA_SIZE: usize = 2048;
/// Bound the largest in-memory read of an image-provided ISO extent.
pub const MAX_READ_SIZE: usize = 256 * 1024 * 1024;
const MAX_DIRECTORY_BYTES: usize = 64 * 1024 * 1024;
const MAX_DIRECTORY_ENTRIES: usize = 16_384;
/// Offset nel file del settore LBA `BASE_LBA`.
pub const BASE_OFF: u64 = 455_754_096;
pub const BASE_LBA: u32 = 205_023;

pub struct Disc {
    file: File,
    sector_size: u64,
    base_data_off: u64,
    base_lba: u32,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub lba: u32,
    pub size: u32,
    pub is_dir: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TocTrack {
    pub number: u8,
    pub ctrl: u8,
    pub start_fad: u32,
}

#[derive(Clone, Debug)]
pub struct DiscToc {
    pub tracks: Vec<TocTrack>,
    pub leadout_fad: u32,
}

