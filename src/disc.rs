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
        let sectors = (size + DATA_SIZE - 1) / DATA_SIZE;
        let mut out = Vec::with_capacity(sectors * DATA_SIZE);
        for i in 0..sectors {
            self.file.seek(SeekFrom::Start(self.offset_of(lba) + i as u64 * SECTOR_SIZE))?;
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
        self.walk(root_lba, root_size, "", &mut out, 0)?;
        Ok(out)
    }

    fn walk(&mut self, lba: u32, size: u32, prefix: &str, out: &mut Vec<Entry>, depth: u32) -> std::io::Result<()> {
        if depth > 8 || size == 0 || lba == 0 {
            return Ok(());
        }
        let data = self.read_at(lba, size as usize)?;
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
            out.push(Entry { path: path.clone(), lba: ext_lba, size: ext_size, is_dir });
            if is_dir {
                self.walk(ext_lba, ext_size, &format!("{}/", path), out, depth + 1)?;
            }
        }
        Ok(())
    }

    /// Cerca una voce per nome (case-insensitive, con o senza punto e versione).
    pub fn find(&self, entries: &[Entry], name: &str) -> Option<Entry> {
        let want = name.to_ascii_uppercase();
        entries.iter().find(|e| {
            let base = e.path.rsplit('/').next().unwrap_or(&e.path).to_ascii_uppercase();
            let trimmed = base.split(';').next().unwrap_or(&base);
            trimmed == want || trimmed.trim_end_matches('.') == want
        }).cloned()
    }
}
