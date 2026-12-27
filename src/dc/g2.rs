// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// mappa dei registri dell'interfaccia G2 (DMA AICA/Ext1/Ext2/Dev) e semantica
// del trasferimento (core/hw/aica/aica_if.cpp, core/hw/holly/sb.h).
//! Registri dell'interfaccia G2 lato SH-4: quattro canali DMA (AICA, Ext1,
//! Ext2, Dev) con indirizzi, lunghezza, direzione, trigger, abilitazione,
//! avvio, sospensione e i contatori di trasferimento. Il canale AICA copia
//! fra la RAM di sistema e la wave memory dell'AICA.

/// Base dei registri dell'interfaccia G2 (alias P2 0xA05F7800).
pub const BASE: u32 = 0x005F_7800;
/// Numero di canali DMA: AICA, Ext1, Ext2, Dev.
pub const CHANNELS: usize = 4;
/// Il canale che parla con l'AICA e' il primo.
pub const AICA: usize = 0;

/// Offset dei registri dentro un canale.
pub const STAG: u32 = 0x00;
pub const STAR: u32 = 0x04;
pub const LEN: u32 = 0x08;
pub const DIR: u32 = 0x0C;
pub const TSEL: u32 = 0x10;
pub const EN: u32 = 0x14;
pub const ST: u32 = 0x18;
pub const SUSP: u32 = 0x1C;

/// Bit di SB_ADSUSP che segnala il trasferimento finito.
pub const SUSP_DONE: u32 = 0x10;

/// Un canale DMA dell'interfaccia G2.
#[derive(Clone, Copy, Default)]
pub struct Channel {
    pub stag: u32,
    pub star: u32,
    pub len: u32,
    pub dir: u32,
    pub tsel: u32,
    pub en: u32,
    pub st: u32,
    pub susp: u32,
    /// Contatore indirizzo sulla destinazione (lato G2).
    pub stagd: u32,
    /// Contatore indirizzo sulla sorgente (root bus).
    pub stard: u32,
    /// Contatore dei byte trasferiti.
    pub lend: u32,
}

/// Trasferimento richiesto dalla scrittura del registro di avvio.
#[derive(Clone, Copy)]
pub struct Transfer {
    pub channel: usize,
    pub src: u32,
    pub dst: u32,
    pub len: u32,
}

pub struct G2 {
    pub channels: [Channel; CHANNELS],
    /// Registri dei tempi di attesa del G2 e del range ammesso.
    pub dsto: u32,
    pub trto: u32,
    pub mdmtow: u32,
    pub mdw: u32,
    pub apro: u32,
    /// Scritture del guest ai registri (indirizzo, valore): serve a capire
    /// come il gioco usa il DMA.
    pub writes: Vec<(u32, u32)>,
    /// Quante volte il guest ha scritto un registro di sospensione con zero.
    pub susp_writes: u64,
    /// Trasferimento in attesa di essere eseguito.
    pending: Option<Transfer>,
}

impl G2 {
    pub fn new() -> G2 {
        G2 {
            channels: [Channel::default(); CHANNELS],
            dsto: 0,
            trto: 0,
            mdmtow: 0,
            mdw: 0,
            apro: 0x7f00,
            writes: Vec::new(),
            susp_writes: 0,
            pending: None,
        }
    }

    /// Il registro e' uno di quelli dell'interfaccia G2?
    pub fn contains(phys: u32) -> bool {
        (BASE..=BASE + 0xFF).contains(&phys)
    }

    /// Il canale e il registro dentro il canale, per un offset della finestra.
    pub fn split(off: u32) -> Option<(usize, u32)> {
        if off >= 0x80 {
            return None;
        }
        Some(((off / 0x20) as usize, off % 0x20))
    }

    /// Valore grezzo di un registro a 32 bit.
    fn raw(&self, off: u32) -> u32 {
        if let Some((index, reg)) = Self::split(off) {
            let c = &self.channels[index];
            return match reg {
                STAG => c.stag,
                STAR => c.star,
                LEN => c.len,
                DIR => c.dir,
                TSEL => c.tsel,
                EN => c.en,
                ST => c.st,
                SUSP => c.susp,
                _ => 0,
            };
        }
        match off {
            0x80 => 0,
            0x90 => self.dsto,
            0x94 => self.trto,
            0x98 => self.mdmtow,
            0x9C => self.mdw,
            0xBC => self.apro,
            // Contatori di trasferimento: indirizzo sulla destinazione,
            // indirizzo sulla sorgente, byte trasferiti.
            0xC0 | 0xD0 | 0xE0 | 0xF0 => self.channels[((off - 0xC0) / 0x10) as usize].stagd,
            0xC4 | 0xD4 | 0xE4 | 0xF4 => self.channels[((off - 0xC0) / 0x10) as usize].stard,
            0xC8 | 0xD8 | 0xE8 | 0xF8 => self.channels[((off - 0xC0) / 0x10) as usize].lend,
            _ => 0,
        }
    }

    /// Scrive un registro grezzo e restituisce il nuovo valore.
    fn poke_raw(&mut self, off: u32, value: u32) -> u32 {
        if let Some((index, reg)) = Self::split(off) {
            let c = &mut self.channels[index];
            match reg {
                STAG => c.stag = value,
                STAR => c.star = value,
                LEN => c.len = value,
                DIR => c.dir = value,
                TSEL => c.tsel = value,
                EN => c.en = value,
                ST => c.st = value,
                SUSP => c.susp = value,
                _ => {}
            }
            return value;
        }
        match off {
            0x90 => self.dsto = value,
            0x94 => self.trto = value,
            0x98 => self.mdmtow = value,
            0x9C => self.mdw = value,
            0xBC => {
                // Solo la sequenza magica abilita la scrittura (Flycast,
                // Write_SB_G2APRO): e' la coppia 0x4659 nei bit alti.
                if (value >> 16) == 0x4659 {
                    self.apro = value & 0x0000_7f7f;
                }
                return self.apro;
            }
            _ => {}
        }
        value
    }

    /// Lettura di un registro (1, 2 o 4 byte).
    pub fn read(&self, off: u32, size: u32) -> u32 {
        let base = off & !3;
        let value = self.raw(base);
        match size {
            1 => (value >> ((off & 3) * 8)) & 0xFF,
            2 => (value >> ((off & 2) * 8)) & 0xFFFF,
            _ => value,
        }
    }

    /// Lettura del registro di avvio: con l'interrupt del DMA audio in
    /// attesa restituisce 1 una volta sola (Flycast, Read_SB_ADST).
    pub fn read_st(&mut self, index: usize, irq_pending: bool) -> u32 {
        let c = &mut self.channels[index];
        if irq_pending && c.st & 2 == 0 {
            c.st |= 2;
            return 1;
        }
        c.st &= !2;
        c.st
    }

    /// Scrittura di un registro (1, 2 o 4 byte).
    pub fn write(&mut self, off: u32, size: u32, value: u32) {
        let base = off & !3;
        let merged = match size {
            1 => {
                let shift = (off & 3) * 8;
                (self.raw(base) & !(0xFFu32 << shift)) | ((value & 0xFF) << shift)
            }
            2 => {
                let shift = (off & 2) * 8;
                (self.raw(base) & !(0xFFFFu32 << shift)) | ((value & 0xFFFF) << shift)
            }
            _ => value,
        };
        if self.writes.len() < 64 && !(base % 0x20 == SUSP && merged == 0) {
            self.writes.push((BASE + base, merged));
        }
        if base % 0x20 == SUSP && merged == 0 {
            self.susp_writes += 1;
        }
        let prev_st = match Self::split(base) {
            Some((index, reg)) if reg == ST => self.channels[index].st,
            _ => 0,
        };
        self.poke_raw(base, merged);
        // Scrivere il registro di avvio con il bit 0 acceso e il canale
        // abilitato avvia il trasferimento (Flycast, Write_SB_ADST).
        if let Some((index, reg)) = Self::split(base) {
            if reg == ST && merged & 1 != 0 && prev_st & 1 == 0 {
                let c = self.channels[index];
                if c.en == 1 {
                    let len = c.len & 0x7FFF_FFFF;
                    let (src, dst) = if c.dir == 1 {
                        (c.stag, c.star)
                    } else {
                        (c.star, c.stag)
                    };
                    self.pending = Some(Transfer { channel: index, src, dst, len });
                }
            }
        }
    }

    /// Il trasferimento richiesto, se c'e'.
    pub fn take_transfer(&mut self) -> Option<Transfer> {
        self.pending.take()
    }

    /// Fine del trasferimento: il canale e' fermo, la lunghezza azzerata e
    /// il registro di sospensione segnala il completamento (Flycast,
    /// dma_end_sched).
    pub fn complete(&mut self, transfer: &Transfer) {
        let c = &mut self.channels[transfer.channel];
        // Il bit 31 della lunghezza chiede di disabilitare il canale.
        if c.len & 0x8000_0000 != 0 {
            c.en = 0;
        }
        c.star = c.star.wrapping_add(transfer.len);
        c.stag = c.stag.wrapping_add(transfer.len);
        c.st = 0;
        c.len = 0;
        c.susp |= SUSP_DONE;
        c.stard = c.star;
        c.stagd = c.stag;
        c.lend = transfer.len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scrivere il registro di avvio con il canale abilitato prepara il
    /// trasferimento: sorgente e destinazione come programmed.
    #[test]
    fn avvio_prepara_il_trasferimento() {
        let mut g = G2::new();
        g.write(STAR, 4, 0x0CFF0_0000);
        g.write(STAG, 4, 0x0099_0000);
        g.write(LEN, 4, 0x40);
        g.write(EN, 4, 1);
        g.write(ST, 4, 1);
        let t = g.take_transfer().expect("trasferimento richiesto");
        assert_eq!(t.src, 0x0CFF0_0000);
        assert_eq!(t.dst, 0x0099_0000);
        assert_eq!(t.len, 0x40);
    }

    /// Senza abilitazione il canale non trasferisce.
    #[test]
    fn canale_disabilitato_non_trasferisce() {
        let mut g = G2::new();
        g.write(STAR, 4, 0x0CFF0_0000);
        g.write(LEN, 4, 0x40);
        g.write(ST, 4, 1);
        assert!(g.take_transfer().is_none());
    }

    /// La direzione invertita scambia sorgente e destinazione.
    #[test]
    fn direzione_invertita_scambia_sorgente_e_destinazione() {
        let mut g = G2::new();
        g.write(STAR, 4, 0x0CFF0_0000);
        g.write(STAG, 4, 0x0099_0000);
        g.write(LEN, 4, 0x40);
        g.write(DIR, 4, 1);
        g.write(EN, 4, 1);
        g.write(ST, 4, 1);
        let t = g.take_transfer().expect("trasferimento richiesto");
        assert_eq!(t.src, 0x0099_0000);
        assert_eq!(t.dst, 0x0CFF0_0000);
    }

    /// A trasferimento finito il canale e' fermo, la lunghezza e' zero e il
    /// bit di sospensione segnala il completamento.
    #[test]
    fn fine_trasferimento_azzera_la_lunghezza_e_alza_il_bit_di_sospensione() {
        let mut g = G2::new();
        g.write(STAR, 4, 0x0CFF0_0000);
        g.write(STAG, 4, 0x0099_0000);
        g.write(LEN, 4, 0x40);
        g.write(EN, 4, 1);
        g.write(ST, 4, 1);
        let t = g.take_transfer().unwrap();
        g.complete(&t);
        assert_eq!(g.raw(ST), 0);
        assert_eq!(g.raw(LEN), 0);
        assert_eq!(g.raw(SUSP) & SUSP_DONE, SUSP_DONE);
        assert_eq!(g.raw(STAR), 0x0CFF0_0040);
    }

    /// Il range ammesso del G2 si scrive solo con la sequenza magica.
    #[test]
    fn il_range_ammesso_si_scrive_solo_con_la_sequenza_magica() {
        let mut g = G2::new();
        g.write(0xBC, 4, 0x0000_1234);
        assert_eq!(g.raw(0xBC), 0x7f00);
        g.write(0xBC, 4, 0x4659_004f);
        assert_eq!(g.raw(0xBC), 0x004f);
    }
}
