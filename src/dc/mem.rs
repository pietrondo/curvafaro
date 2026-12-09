//! Mappa di memoria del Dreamcast.
//!
//! La RAM principale (16 MB) è visibile in tre finestre: 0x8C000000 (in cache),
//! 0xAC000000 (senza cache) e 0x0C000000 (specchio). La VRAM del PVR sta a
//! 0xA5000000 (texture) e 0xA6000000 (framebuffer), la RAM dell'AICA a
//! 0xA0800000. Tutto il resto è hardware: i registri vengono conservati, ma
//! gli accessi non ancora emulati vengono contati per sapere cosa manca.

use std::collections::HashMap;

pub const RAM_SIZE: usize = 16 * 1024 * 1024;
pub const VRAM_SIZE: usize = 8 * 1024 * 1024;
pub const AICA_SIZE: usize = 2 * 1024 * 1024;

pub struct Memory {
    pub ram: Vec<u8>,
    pub vram: Vec<u8>,
    pub aica: Vec<u8>,
    /// Registri hardware: scritture e letture tornano indietro.
    pub regs: HashMap<u32, u32>,
    /// Accessi a zone non ancora emulate (per capire cosa manca).
    pub unmapped: HashMap<u32, u64>,
    pub unmapped_total: u64,
    /// Dettaglio dei primi accessi non emulati: (indirizzo, è una scrittura, valore).
    pub unmapped_log: Vec<(u32, bool, u32)>,
    /// Stato del segnale video del PVR.
    pub video: Video,
    /// Accessi ai registri Holly (0xA05F0000-0xA05F8FFF): (indirizzo, scrittura, valore).
    pub holly_log: Vec<(u32, bool, u32)>,
    /// Per ogni registro Holly: (accessi, ultimo valore, è una scrittura).
    pub holly_stats: std::collections::BTreeMap<u32, (u64, u32, bool)>,
}

/// Timing video: un frame dura `steps_per_frame` istruzioni; il vertical blank
/// occupa la prima parte del frame. Il gioco aspetta questo segnale per
/// sincronizzarsi (registro SPG_STATUS, bit 0 e 3).
pub struct Video {
    pub position: u64,
    pub frame: u64,
    pub steps_per_frame: u64,
}

impl Video {
    pub fn new() -> Video {
        Video { position: 0, frame: 0, steps_per_frame: 2_000_000 }
    }

    /// Avanza il tempo; restituisce true quando inizia un nuovo frame.
    pub fn tick(&mut self, steps: u64) -> bool {
        self.position += steps;
        if self.position >= self.steps_per_frame {
            self.position -= self.steps_per_frame;
            self.frame += 1;
            return true;
        }
        false
    }

    pub fn in_vblank(&self) -> bool {
        self.position < self.steps_per_frame / 16
    }

    /// SPG_STATUS: bit 0 (VSYNC) e bit 3 (VBLANK) attivi nel vertical blank.
    pub fn status(&self) -> u32 {
        if self.in_vblank() { 0x9 } else { 0x0 }
    }
}

impl Memory {
    pub fn new() -> Memory {
        Memory {
            ram: vec![0; RAM_SIZE],
            vram: vec![0; VRAM_SIZE],
            aica: vec![0; AICA_SIZE],
            regs: HashMap::new(),
            unmapped: HashMap::new(),
            unmapped_total: 0,
            unmapped_log: Vec::new(),
            video: Video::new(),
            holly_log: Vec::new(),
            holly_stats: std::collections::BTreeMap::new(),
        }
    }

    /// Registra un accesso ai registri Holly, per capire come il gioco
    /// configura l'hardware.
    fn note_holly(&mut self, a: u32, write: bool, value: u32) {
        let e = self.holly_stats.entry(a).or_insert((0, 0, false));
        e.0 += 1;
        e.1 = value;
        e.2 = write;
        if self.holly_log.len() < 200 {
            self.holly_log.push((a, write, value));
        }
    }

    fn note_access(&mut self, addr: u32, write: bool, value: u32) {
        let page = addr & 0xFFFF_F000;
        *self.unmapped.entry(page).or_insert(0) += 1;
        self.unmapped_total += 1;
        if self.unmapped_log.len() < 60 {
            self.unmapped_log.push((addr, write, value));
        }
    }

    /// Le zone hardware note ma non ancora emulate.
    pub fn top_unmapped(&self, n: usize) -> Vec<(u32, u64)> {
        let mut v: Vec<(u32, u64)> = self.unmapped.iter().map(|(a, c)| (*a, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }

    /// Offset nella RAM principale, se l'indirizzo cade in una delle sue finestre.
    #[inline]
    fn ram_offset(a: u32) -> Option<usize> {
        match a {
            0x8C00_0000..=0x8CFF_FFFF | 0xAC00_0000..=0xACFF_FFFF | 0x0C00_0000..=0x0CFF_FFFF => {
                Some((a & 0x00FF_FFFF) as usize)
            }
            _ => None,
        }
    }

    #[inline]
    fn vram_offset(a: u32) -> Option<usize> {
        match a {
            0xA500_0000..=0xA57F_FFFF | 0xA600_0000..=0xA67F_FFFF => Some((a & 0x007F_FFFF) as usize),
            _ => None,
        }
    }

    #[inline]
    fn aica_offset(a: u32) -> Option<usize> {
        match a {
            0xA080_0000..=0xA09F_FFFF => Some((a & 0x001F_FFFF) as usize),
            _ => None,
        }
    }

    pub fn read8(&mut self, addr: u32) -> u8 {
        let a = addr & 0xFFFF_FFFF;
        if let Some(o) = Self::ram_offset(a) {
            return self.ram[o];
        }
        if let Some(o) = Self::vram_offset(a) {
            return self.vram[o];
        }
        if let Some(o) = Self::aica_offset(a) {
            return self.aica[o];
        }
        self.note_access(a, false, 0);
        (self.regs.get(&(a & !3)).copied().unwrap_or(0) >> ((a & 3) * 8)) as u8
    }

    pub fn read16(&mut self, addr: u32) -> u16 {
        let a = addr & !1;
        if let Some(o) = Self::ram_offset(a) {
            return u16::from_le_bytes([self.ram[o], self.ram[o + 1]]);
        }
        if let Some(o) = Self::vram_offset(a) {
            return u16::from_le_bytes([self.vram[o], self.vram[o + 1]]);
        }
        if let Some(o) = Self::aica_offset(a) {
            return u16::from_le_bytes([self.aica[o], self.aica[o + 1]]);
        }
        self.note_access(a, false, 0);
        (self.regs.get(&(a & !3)).copied().unwrap_or(0) >> ((a & 2) * 8)) as u16
    }

    pub fn read32(&mut self, addr: u32) -> u32 {
        let a = addr & !3;
        if let Some(o) = Self::ram_offset(a) {
            return u32::from_le_bytes([self.ram[o], self.ram[o + 1], self.ram[o + 2], self.ram[o + 3]]);
        }
        if let Some(o) = Self::vram_offset(a) {
            return u32::from_le_bytes([self.vram[o], self.vram[o + 1], self.vram[o + 2], self.vram[o + 3]]);
        }
        if let Some(o) = Self::aica_offset(a) {
            return u32::from_le_bytes([self.aica[o], self.aica[o + 1], self.aica[o + 2], self.aica[o + 3]]);
        }
        let phys = a & 0x1FFF_FFFF;
        if phys == 0x005F_810C {
            return self.video.status();
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 {
            self.note_holly(a, false, 0);
        }
        self.note_access(a, false, 0);
        self.regs.get(&a).copied().unwrap_or(0)
    }

    pub fn write8(&mut self, addr: u32, v: u8) {
        let a = addr & 0xFFFF_FFFF;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o] = v;
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o] = v;
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o] = v;
            return;
        }
        self.note_access(a, true, v as u32);
        let base = a & !3;
        let cur = self.regs.get(&base).copied().unwrap_or(0);
        let shift = (a & 3) * 8;
        let mask = !(0xFFu32 << shift);
        self.regs.insert(base, (cur & mask) | ((v as u32) << shift));
    }

    pub fn write16(&mut self, addr: u32, v: u16) {
        let a = addr & !1;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o..o + 2].copy_from_slice(&v.to_le_bytes());
            return;
        }
        self.note_access(a, true, v as u32);
        let base = a & !3;
        let cur = self.regs.get(&base).copied().unwrap_or(0);
        let shift = (a & 2) * 8;
        let mask = !(0xFFFFu32 << shift);
        self.regs.insert(base, (cur & mask) | ((v as u32) << shift));
    }

    pub fn write32(&mut self, addr: u32, v: u32) {
        let a = addr & !3;
        if let Some(o) = Self::ram_offset(a) {
            self.ram[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        if phys & 0x1FFF_0000 == 0x005F_0000 {
            self.note_holly(a, true, v);
        }
        self.note_access(a, true, v);
        self.regs.insert(a, v);
    }
}
