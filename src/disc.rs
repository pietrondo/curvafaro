//! Lettore del disco: NRG (Nero) che contiene l'area dati ad alta densità di un
//! GD-ROM Dreamcast, con filesystem ISO9660.
//!
//! Geometria dei settori verificata sul disco "Sega GT.nrg":
//! settore da 2336 byte, 8 byte di subheader, 2048 byte di dati utili.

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
    None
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

impl Disc {
    pub fn open(path: &str) -> std::io::Result<Disc> {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let key = format!("{path}|{}|{modified}", metadata.len());
        let (sector_size, base_data_off, base_lba) = if let Some(found) = load_cached_geometry(&key) {
            found
        } else {
            let detected = Self::detect_geometry(&mut file);
            save_cached_geometry(&key, detected);
            detected
        };
        Ok(Disc {
            file,
            sector_size,
            base_data_off,
            base_lba,
        })
    }

    fn detect_geometry(file: &mut File) -> (u64, u64, u32) {
        let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
        // Fast path: known European Sega GT NRG layout (2336-byte sectors, 8-byte subheader).
        for lba in 205_008..205_040u32 {
            let rel = lba as i64 - BASE_LBA as i64;
            let off = (BASE_OFF as i64 + rel * SECTOR_SIZE as i64 + DATA_OFFSET as i64).max(0) as u64;
            if off + 7 <= file_len && file.seek(SeekFrom::Start(off)).is_ok() {
                let mut sig = [0u8; 7];
                if file.read_exact(&mut sig).is_ok() && &sig == b"\x01CD001\x01" {
                    return (SECTOR_SIZE, BASE_OFF + DATA_OFFSET, BASE_LBA);
                }
            }
        }
        // General path: scan image for ISO9660 Primary Volume Descriptor ("\x01CD001\x01"),
        // supporting DiscJuggler (.cdi), Nero (.nrg), and plain 2048-byte (.iso) images.
        if let Some(found) = Self::scan_iso_geometry(file, file_len) {
            return found;
        }
        (SECTOR_SIZE, BASE_OFF + DATA_OFFSET, BASE_LBA)
    }

    fn scan_iso_geometry(file: &mut File, file_len: u64) -> Option<(u64, u64, u32)> {
        const SIG: &[u8; 7] = b"\x01CD001\x01";
        const CHUNK: usize = 4 * 1024 * 1024;
        if file_len < DATA_SIZE as u64 {
            return None;
        }
        let mut buf = vec![0u8; CHUNK + SIG.len()];
        let mut pos = 0u64;
        let mut pvd_off = None;
        while pos < file_len && pvd_off.is_none() {
            file.seek(SeekFrom::Start(pos)).ok()?;
            let to_read = (file_len - pos).min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..to_read]).ok()?;
            if let Some(idx) = buf[..to_read].windows(SIG.len()).position(|w| w == SIG) {
                let candidate = pos + idx as u64;
                if candidate + DATA_SIZE as u64 <= file_len {
                    pvd_off = Some(candidate);
                    break;
                }
            }
            if to_read <= SIG.len() {
                break;
            }
            pos += (to_read - SIG.len() + 1) as u64;
        }
        let pvd_off = pvd_off?;
        let mut pvd = [0u8; DATA_SIZE];
        file.seek(SeekFrom::Start(pvd_off)).ok()?;
        file.read_exact(&mut pvd).ok()?;
        let root_lba = Self::le32(&pvd, 156 + 2);

        // Detect sector stride from the subsequent ISO9660 volume descriptor (terminator/SVD).
        let mut sec_sz = 2048u64;
        for cand in [2048u64, 2336, 2352] {
            if pvd_off + cand + 6 <= file_len && file.seek(SeekFrom::Start(pvd_off + cand + 1)).is_ok() {
                let mut next_sig = [0u8; 5];
                if file.read_exact(&mut next_sig).is_ok() && &next_sig == b"CD001" {
                    sec_sz = cand;
                    break;
                }
            }
        }
        // Locate the root directory's "." entry (name [0x00]) to derive the exact PVD LBA.
        let mut pvd_lba = 16u32;
        for delta in 1..64u32 {
            let off = pvd_off + delta as u64 * sec_sz;
            if off + 64 > file_len {
                break;
            }
            let mut dir_head = [0u8; 64];
            if file.seek(SeekFrom::Start(off)).is_ok() && file.read_exact(&mut dir_head).is_ok() {
                if dir_head[0] >= 34
                    && dir_head[32] == 1
                    && dir_head[33] == 0
                    && Self::le32(&dir_head, 2) == root_lba
                    && root_lba >= delta
                {
                    pvd_lba = root_lba - delta;
                    break;
                }
            }
        }
        Some((sec_sz, pvd_off, pvd_lba))
    }

    fn offset_of(&self, lba: u32) -> u64 {
        let rel = lba as i64 - self.base_lba as i64;
        (self.base_data_off as i64 + rel * self.sector_size as i64).max(0) as u64
    }

    /// Legge `size` byte a partire dal settore `lba`.
    pub fn read_at(&mut self, lba: u32, size: usize) -> std::io::Result<Vec<u8>> {
        if size > MAX_READ_SIZE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "requested disc extent exceeds the {MAX_READ_SIZE}-byte in-memory read limit"
                ),
            ));
        }
        let sectors = size.checked_add(DATA_SIZE - 1).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "disc extent size overflow")
        })? / DATA_SIZE;
        let capacity = sectors.checked_mul(DATA_SIZE).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "disc extent capacity overflow",
            )
        })?;
        if sectors != 0 {
            let last_sector_offset = (sectors as u64 - 1)
                .checked_mul(self.sector_size)
                .and_then(|span| self.offset_of(lba).checked_add(span))
                .and_then(|offset| offset.checked_add(DATA_SIZE as u64))
                .ok_or_else(|| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "disc extent offset overflow",
                    )
                })?;
            if last_sector_offset > self.file.metadata()?.len() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "disc extent reaches beyond the image file",
                ));
            }
        }
        let mut out = Vec::with_capacity(capacity);
        let mut buf = vec![0u8; DATA_SIZE];
        self.file.seek(SeekFrom::Start(self.offset_of(lba)))?;
        let gap = self.sector_size.saturating_sub(DATA_SIZE as u64);
        for i in 0..sectors {
            self.file.read_exact(&mut buf)?;
            out.extend_from_slice(&buf);
            if i + 1 < sectors && gap > 0 {
                self.file.seek(SeekFrom::Current(gap as i64))?;
            }
        }
        out.truncate(size);
        Ok(out)
    }

    /// Legge un settore dati (2048 byte), come fa il GD-ROM.
    pub fn read_sector(&mut self, lba: u32) -> std::io::Result<Vec<u8>> {
        self.read_at(lba, DATA_SIZE)
    }

    /// Trova il descrittore di volume primario e ne restituisce i byte.
    pub fn primary_volume_descriptor(&mut self) -> std::io::Result<Vec<u8>> {
        if let Ok(sector) = self.read_sector(self.base_lba) {
            if sector[0] == 1 && &sector[1..6] == b"CD001" {
                return Ok(sector);
            }
        }
        let start = self.base_lba.saturating_sub(16);
        let end = self.base_lba.saturating_add(32);
        for lba in start..end {
            let Ok(sector) = self.read_sector(lba) else {
                continue;
            };
            if sector[0] == 1 && &sector[1..6] == b"CD001" {
                return Ok(sector);
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "nessun descrittore di volume ISO9660 trovato",
        ))
    }

    fn le32(buf: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]])
    }

    /// Elenca tutte le voci del filesystem, cartelle comprese.
    pub fn list(&mut self) -> std::io::Result<Vec<Entry>> {
        let pvd = self.primary_volume_descriptor()?;
        let root_lba = Self::le32(&pvd, 156 + 2);
        let root_size = Self::le32(&pvd, 156 + 10);
        let mut out = Vec::new();
        let mut directory_budget = MAX_DIRECTORY_BYTES;
        self.walk(root_lba, root_size, "", &mut out, 0, &mut directory_budget)?;
        Ok(out)
    }

    fn walk(
        &mut self,
        lba: u32,
        size: u32,
        prefix: &str,
        out: &mut Vec<Entry>,
        depth: u32,
        directory_budget: &mut usize,
    ) -> std::io::Result<()> {
        if depth > 8 || size == 0 || lba == 0 {
            return Ok(());
        }
        let size = size as usize;
        if size > *directory_budget {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ISO directory tree exceeds the total directory-data limit",
            ));
        }
        *directory_budget -= size;
        let data = self.read_at(lba, size)?;
        let mut pos = 0usize;
        while pos + 34 <= data.len() {
            let rec_len = data[pos] as usize;
            if rec_len == 0 {
                pos = (pos / DATA_SIZE + 1) * DATA_SIZE;
                continue;
            }
            if pos + rec_len > data.len() || rec_len < 34 {
                break;
            }
            let rec = &data[pos..pos + rec_len];
            pos += rec_len;
            let name_len = rec[32] as usize;
            if name_len == 0 || 33 + name_len > rec.len() {
                continue;
            }
            let raw = &rec[33..33 + name_len];
            if raw[0] == 0x00 || raw[0] == 0x01 {
                continue; // "." e ".."
            }
            let name: String = raw.iter().map(|&b| b as char).collect();
            let ext_lba = Self::le32(rec, 2);
            let ext_size = Self::le32(rec, 10);
            let is_dir = rec[25] & 2 != 0;
            let path = format!("{}{}", prefix, name);
            if out.len() >= MAX_DIRECTORY_ENTRIES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "ISO directory tree exceeds the total entry limit",
                ));
            }
            out.push(Entry {
                path: path.clone(),
                lba: ext_lba,
                size: ext_size,
                is_dir,
            });
            if is_dir {
                self.walk(
                    ext_lba,
                    ext_size,
                    &format!("{}/", path),
                    out,
                    depth + 1,
                    directory_budget,
                )?;
            }
        }
        Ok(())
    }

    /// Cerca una voce per nome (case-insensitive, con o senza punto e versione).
    pub fn find(&self, entries: &[Entry], name: &str) -> Option<Entry> {
        let want = name.to_ascii_uppercase();
        entries
            .iter()
            .find(|e| {
                let base = e
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&e.path)
                    .to_ascii_uppercase();
                let trimmed = base.split(';').next().unwrap_or(&base);
                trimmed == want || trimmed.trim_end_matches('.') == want
            })
            .cloned()
    }

    /// Reads the disc's Table of Contents from NRG (`DAOI`/`ETNF`) or DiscJuggler CDI
    /// v2.0/v3.0/v3.5 footers. Falls back to a single data track otherwise.
    pub fn toc(&mut self) -> DiscToc {
        if let Some(parsed) = self.parse_nrg_toc() {
            return parsed;
        }
        if let Some(parsed) = self.parse_cdi_toc() {
            return parsed;
        }
        DiscToc {
            tracks: vec![TocTrack {
                number: 1,
                ctrl: 4,
                start_fad: 150,
            }],
            leadout_fad: 356_640,
        }
    }

    fn parse_cdi_toc(&mut self) -> Option<DiscToc> {
        let file_len = self.file.seek(SeekFrom::End(0)).ok()?;
        if file_len < 16 {
            return None;
        }
        self.file.seek(SeekFrom::Start(file_len - 8)).ok()?;
        let mut tail = [0u8; 8];
        self.file.read_exact(&mut tail).ok()?;
        let ver = u32::from_le_bytes(tail[0..4].try_into().ok()?);
        let hdr_val = u32::from_le_bytes(tail[4..8].try_into().ok()?) as u64;
        if !matches!(ver, 0x8000_0004 | 0x8000_0005 | 0x8000_0006) {
            return None;
        }
        let hdr_pos = if ver == 0x8000_0006 {
            file_len.checked_sub(hdr_val)?
        } else {
            hdr_val
        };
        if hdr_pos >= file_len.saturating_sub(8) {
            return None;
        }
        let hdr_len = (file_len - 8 - hdr_pos) as usize;
        if hdr_len > 2 * 1024 * 1024 {
            return None;
        }
        self.file.seek(SeekFrom::Start(hdr_pos)).ok()?;
        let mut buf = vec![0u8; hdr_len];
        self.file.read_exact(&mut buf).ok()?;

        let mut pos = 0usize;
        let read_u16 = |buf: &[u8], p: &mut usize| -> Option<u16> {
            let v = u16::from_le_bytes(buf.get(*p..*p + 2)?.try_into().ok()?);
            *p += 2;
            Some(v)
        };
        let read_u32 = |buf: &[u8], p: &mut usize| -> Option<u32> {
            let v = u32::from_le_bytes(buf.get(*p..*p + 4)?.try_into().ok()?);
            *p += 4;
            Some(v)
        };
        let skip = |buf: &[u8], p: &mut usize, n: usize| -> Option<()> {
            let next = p.checked_add(n)?;
            if next > buf.len() {
                return None;
            }
            *p = next;
            Some(())
        };

        let sessions = read_u16(&buf, &mut pos)? as usize;
        if sessions == 0 || sessions > 32 {
            return None;
        }
        let mut tracks = Vec::new();
        let mut leadout_fad = 0u32;
        for _ in 0..sessions {
            let track_count = read_u16(&buf, &mut pos)? as usize;
            if track_count > 99 {
                return None;
            }
            for _ in 0..track_count {
                let extra_hdr = read_u32(&buf, &mut pos)?;
                if extra_hdr != 0 {
                    skip(&buf, &mut pos, 8)?;
                }
                skip(&buf, &mut pos, 24)?; // two 10-byte markers + 4-byte pad
                let fn_len = *buf.get(pos)? as usize;
                pos += 1;
                skip(&buf, &mut pos, fn_len)?;
                skip(&buf, &mut pos, 19)?;
                let flag = read_u32(&buf, &mut pos)?;
                if flag == 0x8000_0000 {
                    skip(&buf, &mut pos, 8)?;
                }
                skip(&buf, &mut pos, 2)?;
                let _pregap = read_u32(&buf, &mut pos)?;
                let length = read_u32(&buf, &mut pos)?;
                skip(&buf, &mut pos, 6)?;
                let mode = read_u32(&buf, &mut pos)?;
                skip(&buf, &mut pos, 12)?;
                let start_lba = read_u32(&buf, &mut pos)?;
                let _total_len = read_u32(&buf, &mut pos)?;
                skip(&buf, &mut pos, 16)?;
                let _sec_sz_idx = read_u32(&buf, &mut pos)?;
                skip(&buf, &mut pos, 29)?;
                if ver != 0x8000_0004 {
                    skip(&buf, &mut pos, 5)?;
                    let extra = read_u32(&buf, &mut pos)?;
                    if extra == 0xFFFF_FFFF {
                        skip(&buf, &mut pos, 78)?;
                    }
                }
                let ctrl = if mode == 0 { 0 } else { 4 };
                let start_fad = start_lba.saturating_add(150);
                let end_fad = start_fad.saturating_add(length);
                let number = (tracks.len() + 1) as u8;
                tracks.push(TocTrack {
                    number,
                    ctrl,
                    start_fad,
                });
                leadout_fad = leadout_fad.max(end_fad);
            }
            skip(&buf, &mut pos, 12)?;
            if ver != 0x8000_0004 {
                skip(&buf, &mut pos, 1)?;
            }
        }
        if tracks.is_empty() {
            return None;
        }
        Some(DiscToc {
            tracks,
            leadout_fad,
        })
    }

    fn parse_nrg_toc(&mut self) -> Option<DiscToc> {
        let file_len = self.file.seek(SeekFrom::End(0)).ok()?;
        if file_len < 12 {
            return None;
        }
        self.file.seek(SeekFrom::Start(file_len - 12)).ok()?;
        let mut tail = [0u8; 12];
        self.file.read_exact(&mut tail).ok()?;
        let (footer_off, trailer_len) = if &tail[0..4] == b"NER5" {
            (u64::from_be_bytes(tail[4..12].try_into().ok()?), 12u64)
        } else if &tail[4..8] == b"NERO" {
            (
                u32::from_be_bytes(tail[8..12].try_into().ok()?) as u64,
                8u64,
            )
        } else {
            return None;
        };
        if footer_off >= file_len.saturating_sub(trailer_len) {
            return None;
        }
        let footer_len = (file_len - trailer_len - footer_off) as usize;
        if footer_len > 1024 * 1024 {
            return None;
        }
        self.file.seek(SeekFrom::Start(footer_off)).ok()?;
        let mut buf = vec![0u8; footer_len];
        self.file.read_exact(&mut buf).ok()?;

        let mut tracks = Vec::new();
        let mut leadout_fad = 0u32;
        let mut pos = 0usize;
        while pos + 8 <= buf.len() {
            let id = &buf[pos..pos + 4];
            let chunk_len = u32::from_be_bytes(buf[pos + 4..pos + 8].try_into().ok()?) as usize;
            let data_start = pos + 8;
            let data_end = data_start.saturating_add(chunk_len);
            if id == b"END!" || data_end > buf.len() {
                break;
            }
            let data = &buf[data_start..data_end];
            if id == b"DAOI" && data.len() >= 22 {
                let first = data[20];
                let count = (data.len() - 22) / 30;
                for i in 0..count {
                    let t = &data[22 + i * 30..22 + (i + 1) * 30];
                    let sector_size = u16::from_be_bytes([t[12], t[13]]) as u32;
                    let mode = t[14];
                    let start_off = u32::from_be_bytes([t[22], t[23], t[24], t[25]]);
                    let end_off = u32::from_be_bytes([t[26], t[27], t[28], t[29]]);
                    if sector_size == 0 {
                        continue;
                    }
                    let ctrl = if mode == 0x07 { 0 } else { 4 };
                    let start_fad = start_off / sector_size;
                    let end_fad = end_off / sector_size;
                    tracks.push(TocTrack {
                        number: first.saturating_add(i as u8),
                        ctrl,
                        start_fad,
                    });
                    leadout_fad = leadout_fad.max(end_fad);
                }
            } else if id == b"ETNF" {
                let count = data.len() / 20;
                for i in 0..count {
                    let e = &data[i * 20..(i + 1) * 20];
                    let len = u32::from_be_bytes([e[4], e[5], e[6], e[7]]);
                    let mode = u32::from_be_bytes([e[8], e[9], e[10], e[11]]);
                    let lba = u32::from_be_bytes([e[12], e[13], e[14], e[15]]);
                    let sector_size = match mode {
                        0 => 2048u32,
                        7 => 2352u32,
                        _ => 2336u32,
                    };
                    let ctrl = if mode == 7 { 0 } else { 4 };
                    let start_fad = lba.saturating_add(150);
                    let end_fad = start_fad.saturating_add(len / sector_size);
                    let number = tracks.len() as u8 + 1;
                    tracks.push(TocTrack {
                        number,
                        ctrl,
                        start_fad,
                    });
                    leadout_fad = leadout_fad.max(end_fad);
                }
            }
            pos = data_end;
        }
        if tracks.is_empty() {
            return None;
        }
        Some(DiscToc {
            tracks,
            leadout_fad,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_cache_line_parses_round_trip() {
        let key = "C:/games/Sega GT.cdi|798970711|12345";
        let line = format!("{key}\t2336\t455754104\t205023");
        let (parsed_key, geometry) = parse_geometry_line(&line).unwrap();
        assert_eq!(parsed_key, key);
        assert_eq!(geometry, (2336, 455_754_104, 205_023));
        assert!(parse_geometry_line("broken\tline").is_none());
    }

    #[test]
    fn parse_nrg_toc_extracts_daoi_audio_tracks_and_etnf_data_track() {
        // Minimal synthetic NRG v1 footer containing 2 DAOI audio tracks + 1 ETNF data track.
        let mut img = vec![0u8; 64];
        let footer_off = img.len() as u32;

        // DAOI chunk: 22-byte header + 2 * 30-byte track descriptors = 82 bytes.
        img.extend_from_slice(b"DAOI");
        img.extend_from_slice(&82u32.to_be_bytes());
        let mut hdr = [0u8; 22];
        hdr[20] = 1; // first track
        hdr[21] = 2; // last track
        img.extend_from_slice(&hdr);
        // Track 1: audio, sector_size=2352 (BE at +12..14), mode=0x07 (+14), start=150*2352, end=1000*2352.
        let mut t1 = [0u8; 30];
        t1[12..14].copy_from_slice(&2352u16.to_be_bytes());
        t1[14] = 0x07;
        t1[22..26].copy_from_slice(&(150u32 * 2352).to_be_bytes());
        t1[26..30].copy_from_slice(&(1000u32 * 2352).to_be_bytes());
        img.extend_from_slice(&t1);
        // Track 2: audio, start=1000*2352, end=2000*2352.
        let mut t2 = [0u8; 30];
        t2[12..14].copy_from_slice(&2352u16.to_be_bytes());
        t2[14] = 0x07;
        t2[22..26].copy_from_slice(&(1000u32 * 2352).to_be_bytes());
        t2[26..30].copy_from_slice(&(2000u32 * 2352).to_be_bytes());
        img.extend_from_slice(&t2);

        // ETNF chunk: 1 data track at LBA 13250, 100 sectors of 2336 bytes.
        img.extend_from_slice(b"ETNF");
        img.extend_from_slice(&20u32.to_be_bytes());
        img.extend_from_slice(&0u32.to_be_bytes()); // file offset
        img.extend_from_slice(&(100u32 * 2336).to_be_bytes()); // length
        img.extend_from_slice(&3u32.to_be_bytes()); // mode 2 form 1
        img.extend_from_slice(&13250u32.to_be_bytes()); // lba
        img.extend_from_slice(&0u32.to_be_bytes());

        img.extend_from_slice(b"END!");
        img.extend_from_slice(&0u32.to_be_bytes());
        img.extend_from_slice(b"NERO");
        img.extend_from_slice(&footer_off.to_be_bytes());

        let path = std::env::temp_dir().join(format!("segagt-toc-{}.nrg", std::process::id()));
        std::fs::write(&path, &img).unwrap();
        let mut disc = Disc::open(path.to_str().unwrap()).unwrap();
        let toc = disc.toc();
        let _ = std::fs::remove_file(&path);

        assert_eq!(toc.tracks.len(), 3);
        assert_eq!(
            (
                toc.tracks[0].number,
                toc.tracks[0].ctrl,
                toc.tracks[0].start_fad
            ),
            (1, 0, 150)
        );
        assert_eq!(
            (
                toc.tracks[1].number,
                toc.tracks[1].ctrl,
                toc.tracks[1].start_fad
            ),
            (2, 0, 1000)
        );
        assert_eq!(
            (
                toc.tracks[2].number,
                toc.tracks[2].ctrl,
                toc.tracks[2].start_fad
            ),
            (3, 4, 13400)
        );
        assert_eq!(toc.leadout_fad, 13500);
    }

    #[test]
    fn open_detects_cdi_style_2336_sector_iso_geometry_at_arbitrary_lba() {
        // Synthetic 2336-byte/sector image with PVD at LBA 183210, terminator at 183211,
        // root dir at 183212, and a small 1ST_READ.BIN at 183213.
        const SEC: usize = 2336;
        const PVD_LBA: u32 = 183_210;
        const ROOT_LBA: u32 = 183_212;
        const FILE_LBA: u32 = 183_213;
        let lead_pad = 128usize;
        let mut img = vec![0u8; lead_pad + 4 * SEC];

        // Sector 0: PVD (8-byte subheader + 2048-byte user data)
        let pvd = &mut img[lead_pad + 8..lead_pad + 8 + 2048];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 1;
        pvd[156 + 2..156 + 6].copy_from_slice(&ROOT_LBA.to_le_bytes());
        pvd[156 + 10..156 + 14].copy_from_slice(&2048u32.to_le_bytes());

        // Sector 1: Volume Descriptor Set Terminator
        let term = &mut img[lead_pad + SEC + 8..lead_pad + SEC + 8 + 2048];
        term[0] = 0xFF;
        term[1..6].copy_from_slice(b"CD001");
        term[6] = 1;

        // Sector 2: Root directory ("." entry + "1ST_READ.BIN;1")
        let root = &mut img[lead_pad + 2 * SEC + 8..lead_pad + 2 * SEC + 8 + 2048];
        root[0] = 34;
        root[2..6].copy_from_slice(&ROOT_LBA.to_le_bytes());
        root[10..14].copy_from_slice(&2048u32.to_le_bytes());
        root[25] = 2;
        root[32] = 1;
        root[33] = 0;
        let name = b"1ST_READ.BIN;1";
        let rec_len = 34 + name.len();
        root[34] = rec_len as u8;
        root[34 + 2..34 + 6].copy_from_slice(&FILE_LBA.to_le_bytes());
        root[34 + 10..34 + 14].copy_from_slice(&8u32.to_le_bytes());
        root[34 + 32] = name.len() as u8;
        root[34 + 33..34 + 33 + name.len()].copy_from_slice(name);

        // Sector 3: file payload
        let file = &mut img[lead_pad + 3 * SEC + 8..lead_pad + 3 * SEC + 8 + 8];
        file.copy_from_slice(b"SEGAGTOK");

        let path = std::env::temp_dir().join(format!("segagt-cdi-{}.cdi", std::process::id()));
        std::fs::write(&path, &img).unwrap();
        let mut disc = Disc::open(path.to_str().unwrap()).unwrap();
        assert_eq!(disc.sector_size, SEC as u64);
        assert_eq!(disc.base_lba, PVD_LBA);
        let entries = disc.list().unwrap();
        let found = disc.find(&entries, "1ST_READ.BIN").expect("1ST_READ.BIN found");
        assert_eq!(found.lba, FILE_LBA);
        assert_eq!(disc.read_at(found.lba, found.size as usize).unwrap(), b"SEGAGTOK");
        let _ = std::fs::remove_file(&path);
    }
}
