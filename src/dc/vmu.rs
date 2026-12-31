//! Dreamcast Visual Memory Unit (VMU, 128 KB flash) on Maple Port A slot 1.
//!
//! Maple command and media-info layout follows the Dreamcast Maple specification
//! as documented in Flycast (`core/hw/maple/maple_devs.cpp`, GPL-2.0-or-later).
//! Persists the 128 KB VMU image to `{data}/saves/vmu_a1.bin` so Sega GT save
//! files survive across sessions and work with RecompLauncher save backups.

use std::fs;
use std::path::{Path, PathBuf};

pub const VMU_SIZE: usize = 128 * 1024;
pub const VMU_BLOCKS: usize = 256;
pub const VMU_BLOCK_SIZE: usize = 512;

const MFID_1_STORAGE: u32 = 0x0200_0000;
const MFID_2_LCD: u32 = 0x0400_0000;
const MFID_3_CLOCK: u32 = 0x0800_0000;

const MDC_DEVICE_REQUEST: u32 = 0x01;
const MDC_ALL_STATUS_REQ: u32 = 0x02;
const MDC_DEVICE_RESET: u32 = 0x03;
const MDC_DEVICE_KILL: u32 = 0x04;
const MDCF_GET_MEDIA_INFO: u32 = 0x0A;
const MDCF_BLOCK_READ: u32 = 0x0B;
const MDCF_BLOCK_WRITE: u32 = 0x0C;
const MDCF_GET_LAST_ERROR: u32 = 0x0D;
const MDCF_SET_CONDITION: u32 = 0x0E;

const MDRS_DEVICE_STATUS: u8 = 0x05;
const MDRS_DEVICE_STATUS_ALL: u8 = 0x06;
const MDRS_DEVICE_REPLY: u8 = 0x07;
const MDRS_DATA_TRANSFER: u8 = 0x08;
const MDRE_UNKNOWN_FUNCTION: u8 = 0xFE;
const MDRE_UNKNOWN_CMD: u8 = 0xFD;
const MDRE_TRANSMIT_AGAIN: u8 = 0xFC;
const MDRE_FILE_ERROR: u8 = 0xFB;

pub struct Vmu {
    pub connected: bool,
    pub flash: Box<[u8; VMU_SIZE]>,
    pub lcd: [u8; 192],
    pub path: Option<PathBuf>,
    pub reads: u64,
    pub writes: u64,
    dirty: bool,
}

impl Vmu {
    /// Creates an in-memory formatted 128 KB Dreamcast VMU (200 free user blocks).
    pub fn new() -> Self {
        Self {
            connected: true,
            flash: Box::new(formatted_blank_image()),
            lcd: [0; 192],
            path: None,
            reads: 0,
            writes: 0,
            dirty: false,
        }
    }

    /// Attaches a backing file (`{data}/saves/vmu_a1.bin`). Loads an existing
    /// non-empty 128 KB VMU image if present, or writes a freshly formatted one.
    pub fn attach_file(&mut self, path: PathBuf) {
        match fs::read(&path) {
            Ok(bytes) if bytes.len() == VMU_SIZE && bytes.iter().any(|&b| b != 0) => {
                self.flash.copy_from_slice(&bytes);
                self.path = Some(path);
                self.dirty = false;
            }
            Ok(_) => {
                let backup = unique_backup_path(&path);
                match fs::rename(&path, &backup) {
                    Ok(()) => {
                        eprintln!(
                            "warning: unreadable VMU save preserved at {}",
                            backup.display()
                        );
                        self.path = Some(path);
                        self.dirty = true;
                        let _ = self.flush();
                    }
                    Err(error) => {
                        eprintln!(
                            "warning: cannot preserve VMU save {}: {error}; save disabled",
                            path.display()
                        );
                        self.path = None;
                        self.dirty = false;
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.path = Some(path);
                self.dirty = true;
                let _ = self.flush();
            }
            Err(error) => {
                eprintln!(
                    "warning: cannot read VMU save {}: {error}; save disabled",
                    path.display()
                );
                self.path = None;
                self.dirty = false;
            }
        }
    }

    /// Persists the 128 KB VMU image to disk if attached and modified.
    pub fn flush(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let Some(path) = self.path.as_ref() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("bin.tmp");
        fs::write(&tmp, &self.flash[..]).map_err(|e| e.to_string())?;
        if let Err(error) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(error.to_string());
        }
        self.dirty = false;
        Ok(())
    }

    /// Handles a Maple bus command addressed to this VMU (`args` are payload u32s after frame header).
    pub fn handle_maple(&mut self, command: u32, args: &[u32]) -> (u8, Vec<u8>) {
        match command {
            MDC_DEVICE_REQUEST | MDC_ALL_STATUS_REQ => {
                let mut p = Vec::with_capacity(if command == MDC_ALL_STATUS_REQ { 192 } else { 112 });
                p.extend_from_slice(&(MFID_1_STORAGE | MFID_2_LCD | MFID_3_CLOCK).to_le_bytes());
                p.extend_from_slice(&0x403F_7E7Eu32.to_le_bytes()); // clock
                p.extend_from_slice(&0x0010_0500u32.to_le_bytes()); // LCD
                p.extend_from_slice(&0x0041_0F00u32.to_le_bytes()); // storage (128 KB)
                p.push(0xFF); // area code
                p.push(0x00); // direction
                let mut name = [b' '; 30];
                let n = b"Visual Memory";
                name[..n.len()].copy_from_slice(n);
                p.extend_from_slice(&name);
                let mut brand = [b' '; 60];
                let b = b"Produced By or Under License From SEGA ENTERPRISES,LTD.";
                brand[..b.len()].copy_from_slice(b);
                p.extend_from_slice(&brand);
                p.extend_from_slice(&0x007Cu16.to_le_bytes());
                p.extend_from_slice(&0x0082u16.to_le_bytes());
                if command == MDC_ALL_STATUS_REQ {
                    let extra = b"Version 1.005,1999/04/15,315-6208-03,SEGA Visual Memory System BIOS Produced by ";
                    p.extend_from_slice(extra);
                    (MDRS_DEVICE_STATUS_ALL, p)
                } else {
                    (MDRS_DEVICE_STATUS, p)
                }
            }
            MDC_DEVICE_RESET | MDC_DEVICE_KILL => (MDRS_DEVICE_REPLY, Vec::new()),
            MDCF_GET_MEDIA_INFO => {
                let function = args.first().copied().unwrap_or(0);
                match function {
                    MFID_1_STORAGE => {
                        let mut p = Vec::with_capacity(28);
                        p.extend_from_slice(&MFID_1_STORAGE.to_le_bytes());
                        let root_info = 0xFF * VMU_BLOCK_SIZE + 0x40;
                        let total_size = u16::from_le_bytes([
                            self.flash[root_info],
                            self.flash[root_info + 1],
                        ]);
                        if total_size == 0x00FF {
                            p.extend_from_slice(&self.flash[root_info..root_info + 24]);
                        } else {
                            p.extend_from_slice(&default_media_info_bytes());
                        }
                        (MDRS_DATA_TRANSFER, p)
                    }
                    MFID_2_LCD => {
                        let pt = args.get(1).copied().unwrap_or(0);
                        if pt != 0 {
                            (MDRE_UNKNOWN_CMD, Vec::new())
                        } else {
                            let mut p = Vec::with_capacity(8);
                            p.extend_from_slice(&MFID_2_LCD.to_le_bytes());
                            p.extend_from_slice(&[47, 31, 0x10, 2]);
                            (MDRS_DATA_TRANSFER, p)
                        }
                    }
                    _ => (MDRE_UNKNOWN_FUNCTION, Vec::new()),
                }
            }
            MDCF_BLOCK_READ => {
                let function = args.first().copied().unwrap_or(0);
                match function {
                    MFID_1_STORAGE => {
                        let xo = args.get(1).copied().unwrap_or(0);
                        let block = (xo.swap_bytes() & 0xFFFF) as usize;
                        if block >= VMU_BLOCKS {
                            return (MDRE_FILE_ERROR, Vec::new());
                        }
                        let start = block * VMU_BLOCK_SIZE;
                        let mut p = Vec::with_capacity(8 + VMU_BLOCK_SIZE);
                        p.extend_from_slice(&MFID_1_STORAGE.to_le_bytes());
                        p.extend_from_slice(&xo.to_le_bytes());
                        p.extend_from_slice(&self.flash[start..start + VMU_BLOCK_SIZE]);
                        self.reads += 1;
                        (MDRS_DATA_TRANSFER, p)
                    }
                    MFID_2_LCD => {
                        let mnn = args.get(1).copied().unwrap_or(0);
                        let mut p = Vec::with_capacity(8 + 192);
                        p.extend_from_slice(&MFID_2_LCD.to_le_bytes());
                        p.extend_from_slice(&mnn.to_le_bytes());
                        p.extend_from_slice(&self.lcd);
                        (MDRS_DATA_TRANSFER, p)
                    }
                    MFID_3_CLOCK => {
                        if args.get(1).copied().unwrap_or(0) != 0 {
                            (MDRE_TRANSMIT_AGAIN, Vec::new())
                        } else {
                            let mut p = Vec::with_capacity(12);
                            p.extend_from_slice(&MFID_3_CLOCK.to_le_bytes());
                            // Deterministic valid calendar timestamp (2000-09-09 12:00:00).
                            let year: u16 = 2000;
                            p.push((year & 0xFF) as u8);
                            p.push((year >> 8) as u8);
                            p.extend_from_slice(&[9, 9, 12, 0, 0, 0]);
                            (MDRS_DATA_TRANSFER, p)
                        }
                    }
                    _ => (MDRE_UNKNOWN_FUNCTION, Vec::new()),
                }
            }
            MDCF_BLOCK_WRITE => {
                let function = args.first().copied().unwrap_or(0);
                match function {
                    MFID_1_STORAGE => {
                        let bph = args.get(1).copied().unwrap_or(0);
                        let swapped = bph.swap_bytes();
                        let block = (swapped & 0xFFFF) as usize;
                        let phase = ((swapped >> 16) & 0xFF) as usize;
                        let write_addr = block * VMU_BLOCK_SIZE + phase * (VMU_BLOCK_SIZE / 4);
                        let payload_words = args.get(2..).unwrap_or(&[]);
                        let write_len = payload_words.len() * 4;
                        if write_addr + write_len > VMU_SIZE {
                            return (MDRE_FILE_ERROR, Vec::new());
                        }
                        for (i, word) in payload_words.iter().enumerate() {
                            let off = write_addr + i * 4;
                            self.flash[off..off + 4].copy_from_slice(&word.to_le_bytes());
                        }
                        self.writes += 1;
                        self.dirty = true;
                        if phase == 3 && self.flush().is_err() {
                            return (MDRE_FILE_ERROR, Vec::new());
                        }
                        (MDRS_DEVICE_REPLY, Vec::new())
                    }
                    MFID_2_LCD => {
                        let payload_words = args.get(2..).unwrap_or(&[]);
                        let copy_words = payload_words.len().min(self.lcd.len() / 4);
                        for (i, word) in payload_words[..copy_words].iter().enumerate() {
                            self.lcd[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
                        }
                        (MDRS_DEVICE_REPLY, Vec::new())
                    }
                    MFID_3_CLOCK => {
                        if args.get(1).copied().unwrap_or(0) != 0 || args.len() < 4 {
                            (MDRE_TRANSMIT_AGAIN, Vec::new())
                        } else {
                            (MDRS_DEVICE_REPLY, Vec::new())
                        }
                    }
                    _ => (MDRE_UNKNOWN_FUNCTION, Vec::new()),
                }
            }
            MDCF_GET_LAST_ERROR => {
                let _ = self.flush();
                (MDRS_DEVICE_REPLY, Vec::new())
            }
            MDCF_SET_CONDITION => (MDRS_DEVICE_REPLY, Vec::new()),
            _ => (MDRE_UNKNOWN_CMD, Vec::new()),
        }
    }
}

fn unique_backup_path(path: &Path) -> PathBuf {
    let first = path.with_extension("bin.bak");
    if !first.exists() {
        return first;
    }
    for index in 1..1000u32 {
        let candidate = path.with_extension(format!("bin.bak.{index}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    path.with_extension(format!("bin.bak.{}", std::process::id()))
}

/// Resolves the persistent VMU save file path (`{data}/saves/vmu_a1.bin`).
pub fn default_vmu_path() -> PathBuf {
    for key in ["RECOMPLAUNCHER_DATA", "SEGAGT_DATA"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return Path::new(&value).join("saves").join("vmu_a1.bin");
            }
        }
    }
    PathBuf::from("recompdata").join("saves").join("vmu_a1.bin")
}

impl Drop for Vmu {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

fn default_media_info_bytes() -> [u8; 24] {
    let mut b = [0u8; 24];
    b[0..2].copy_from_slice(&0x00FFu16.to_le_bytes()); // total_size (255 = 256 blocks)
    b[2..4].copy_from_slice(&0x0000u16.to_le_bytes()); // partition_number
    b[4..6].copy_from_slice(&0x00FFu16.to_le_bytes()); // system_area_block (root)
    b[6..8].copy_from_slice(&0x00FEu16.to_le_bytes()); // fat_area_block
    b[8..10].copy_from_slice(&0x0001u16.to_le_bytes()); // number_fat_areas_block
    b[10..12].copy_from_slice(&0x00FDu16.to_le_bytes()); // file_info_block (dir)
    b[12..14].copy_from_slice(&0x000Du16.to_le_bytes()); // number_info_blocks (13)
    b[14] = 0; // volume_icon
    b[15] = 0; // reserved1
    b[16..18].copy_from_slice(&0x00C8u16.to_le_bytes()); // save_area_block (200)
    b[18..20].copy_from_slice(&0x001Fu16.to_le_bytes()); // number_of_save_blocks (31)
    b[20..24].copy_from_slice(&0u32.to_le_bytes());
    b
}

/// Builds a standard formatted blank 128 KB Dreamcast VMU filesystem image.
pub fn formatted_blank_image() -> [u8; VMU_SIZE] {
    let mut img = [0u8; VMU_SIZE];

    // Block 255 (Root block).
    let root = 0xFF * VMU_BLOCK_SIZE;
    img[root..root + 16].fill(0x55);
    // BCD timestamp (1999-09-09 00:00:00).
    img[root + 0x30..root + 0x38].copy_from_slice(&[0x19, 0x99, 0x09, 0x09, 0x00, 0x00, 0x00, 0x00]);
    img[root + 0x40..root + 0x58].copy_from_slice(&default_media_info_bytes());

    // Block 254 (FAT: 256 u16 LE entries).
    let fat = 0xFE * VMU_BLOCK_SIZE;
    let set_fat = |buf: &mut [u8], blk: usize, val: u16| {
        let off = fat + blk * 2;
        buf[off..off + 2].copy_from_slice(&val.to_le_bytes());
    };
    for blk in 0..200 {
        set_fat(&mut img, blk, 0xFFFC); // unallocated user block (200 free)
    }
    for blk in 200..241 {
        set_fat(&mut img, blk, 0xFFFA); // reserved/end
    }
    set_fat(&mut img, 241, 0xFFFA); // last directory block
    for blk in 242..=253 {
        set_fat(&mut img, blk, (blk - 1) as u16); // directory chain 253 -> 241
    }
    set_fat(&mut img, 254, 0xFFFA); // FAT itself
    set_fat(&mut img, 255, 0xFFFA); // root block

    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatted_blank_vmu_has_valid_root_and_200_free_fat_blocks() {
        let img = formatted_blank_image();
        let root = 0xFF * VMU_BLOCK_SIZE;
        assert_eq!(&img[root..root + 16], &[0x55; 16]);
        assert_eq!(u16::from_le_bytes([img[root + 0x40], img[root + 0x41]]), 255);
        assert_eq!(u16::from_le_bytes([img[root + 0x46], img[root + 0x47]]), 254);
        assert_eq!(u16::from_le_bytes([img[root + 0x4A], img[root + 0x4B]]), 253);

        let fat = 0xFE * VMU_BLOCK_SIZE;
        for blk in 0..200 {
            let v = u16::from_le_bytes([img[fat + blk * 2], img[fat + blk * 2 + 1]]);
            assert_eq!(v, 0xFFFC, "user block {blk} should be free");
        }
        assert_eq!(
            u16::from_le_bytes([img[fat + 253 * 2], img[fat + 253 * 2 + 1]]),
            252
        );
        assert_eq!(
            u16::from_le_bytes([img[fat + 241 * 2], img[fat + 241 * 2 + 1]]),
            0xFFFA
        );
    }

    #[test]
    fn vmu_maple_block_write_read_and_disk_persistence_round_trip() {
        let dir = std::env::temp_dir().join(format!("curvafaro-vmu-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let save_path = dir.join("vmu_a1.bin");
        let _ = fs::remove_file(&save_path);

        let mut vmu = Vmu::new();
        vmu.attach_file(save_path.clone());

        let (code, info) = vmu.handle_maple(MDC_DEVICE_REQUEST, &[]);
        assert_eq!(code, MDRS_DEVICE_STATUS);
        assert_eq!(info.len(), 112);

        let (code, media) = vmu.handle_maple(MDCF_GET_MEDIA_INFO, &[MFID_1_STORAGE, 0]);
        assert_eq!(code, MDRS_DATA_TRANSFER);
        assert_eq!(media.len(), 28);
        assert_eq!(u16::from_le_bytes([media[4], media[5]]), 255);

        // Write 4 phases (4 * 128 bytes = 512 bytes) to block 5.
        let block = 5u32;
        for phase in 0u32..4 {
            let bph = ((phase << 16) | block).swap_bytes();
            let mut args = Vec::with_capacity(34);
            args.push(MFID_1_STORAGE);
            args.push(bph);
            for w in 0u32..32 {
                args.push(0x5347_0000 | (phase << 8) | w);
            }
            let (wcode, wpay) = vmu.handle_maple(MDCF_BLOCK_WRITE, &args);
            assert_eq!(wcode, MDRS_DEVICE_REPLY);
            assert!(wpay.is_empty());
        }
        let (scode, _) = vmu.handle_maple(MDCF_GET_LAST_ERROR, &[MFID_1_STORAGE, 0]);
        assert_eq!(scode, MDRS_DEVICE_REPLY);

        // Reload into a brand-new VMU instance from disk and verify block 5 via BLOCK_READ.
        let mut reloaded = Vmu::new();
        reloaded.attach_file(save_path.clone());
        let xo = block.swap_bytes();
        let (rcode, rpay) = reloaded.handle_maple(MDCF_BLOCK_READ, &[MFID_1_STORAGE, xo]);
        assert_eq!(rcode, MDRS_DATA_TRANSFER);
        assert_eq!(rpay.len(), 8 + VMU_BLOCK_SIZE);
        for phase in 0usize..4 {
            for w in 0usize..32 {
                let off = 8 + phase * 128 + w * 4;
                let got = u32::from_le_bytes(rpay[off..off + 4].try_into().unwrap());
                assert_eq!(got, 0x5347_0000 | ((phase as u32) << 8) | (w as u32));
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unreadable_vmu_save_is_preserved_as_backup_before_formatting() {
        let dir = std::env::temp_dir().join(format!("curvafaro-vmu-corrupt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let save_path = dir.join("vmu_a1.bin");
        fs::write(&save_path, b"truncated-save").unwrap();
        let existing_backup = save_path.with_extension("bin.bak");
        fs::write(&existing_backup, b"older-backup").unwrap();

        let mut vmu = Vmu::new();
        vmu.attach_file(save_path.clone());

        assert_eq!(fs::read(&existing_backup).unwrap(), b"older-backup");
        let backup = save_path.with_extension("bin.bak.1");
        assert_eq!(fs::read(&backup).unwrap(), b"truncated-save");
        assert_eq!(fs::read(&save_path).unwrap().len(), VMU_SIZE);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn out_of_range_vmu_block_read_returns_file_error() {
        let mut vmu = Vmu::new();
        let xo = (VMU_BLOCKS as u32).swap_bytes();
        let (code, payload) = vmu.handle_maple(MDCF_BLOCK_READ, &[MFID_1_STORAGE, xo]);
        assert_eq!(code, MDRE_FILE_ERROR);
        assert!(payload.is_empty());
    }
}
