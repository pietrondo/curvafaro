//! Lettore del disco: NRG (Nero) che contiene l'area dati ad alta densità di un
//! GD-ROM Dreamcast, con filesystem ISO9660.
//!
//! Geometria dei settori verificata sul disco "Sega GT.nrg":
//! settore da 2336 byte, 8 byte di subheader, 2048 byte di dati utili.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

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
        let file = File::open(path)?;
        Ok(Disc { file })
    }

    fn offset_of(&self, lba: u32) -> u64 {
        let rel = lba as i64 - BASE_LBA as i64;
        (BASE_OFF as i64 + rel * SECTOR_SIZE as i64 + DATA_OFFSET as i64).max(0) as u64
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
                .checked_mul(SECTOR_SIZE)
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
        for i in 0..sectors {
            self.file.seek(SeekFrom::Start(
                self.offset_of(lba) + i as u64 * SECTOR_SIZE,
            ))?;
            let mut buf = vec![0u8; DATA_SIZE];
            self.file.read_exact(&mut buf)?;
            out.extend_from_slice(&buf);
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
        for lba in 205_008..205_040u32 {
            let sector = self.read_sector(lba)?;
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

    /// Reads the disc's Table of Contents from NRG footer chunks (`DAOI`/`ETNF`).
    /// Falls back to a single data track when the image has no NRG footer.
    pub fn toc(&mut self) -> DiscToc {
        if let Some(parsed) = self.parse_nrg_toc() {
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
}
