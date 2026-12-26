// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// mappa dei registri AICA, semantica dei timer, degli interrupt e del DMA interno.
//! Registri dell'AICA: timer, interrupt, DMA interno e mailbox con l'ARM7.
//!
//! La mappa dei registri e' quella di Flycast (core/hw/aica/aica.h): timer
//! A/B/C a 0x2890, interrupt della CPU a 0x289C-0x28B0, interrupt della SH4 a
//! 0x28B4-0x28BC, DMA interno a 0x2880-0x288C, reset dell'ARM7 a 0x2C00 e
//! mailbox L/M a 0x2D00.

/// La finestra dei registri e' di 32 KB, come in Flycast (aica_reg).
pub const REG_SIZE: usize = 0x8000;

pub const TIMER_A: u32 = 0x2890;
pub const TIMER_B: u32 = 0x2894;
pub const TIMER_C: u32 = 0x2898;
pub const SCIEB: u32 = 0x289C;
pub const SCIPD: u32 = 0x28A0;
pub const SCIRE: u32 = 0x28A4;
pub const SCILV0: u32 = 0x28A8;
pub const SCILV1: u32 = 0x28AC;
pub const SCILV2: u32 = 0x28B0;
pub const MCIEB: u32 = 0x28B4;
pub const MCIPD: u32 = 0x28B8;
pub const MCIRE: u32 = 0x28BC;
pub const DMA_ADDR_HI: u32 = 0x2880;
pub const DMA_ADDR_LO: u32 = 0x2884;
pub const DMA_REG: u32 = 0x2888;
pub const DMA_CTRL: u32 = 0x288C;
pub const ARMRST: u32 = 0x2C00;
pub const VREG: u32 = 0x2C01;
pub const REG_L: u32 = 0x2D00;
pub const REG_M: u32 = 0x2D04;

/// Il guest ha scritto ARMRST: l'ARM7 va riavviato.
pub const EV_ARM_RESET: u8 = 1;
/// C'e' un interrupt AICA da consegnare allo SH4.
pub const EV_SH4_IRQ: u8 = 2;
/// Il DMA interno deve partire.
pub const EV_DMA: u8 = 4;
/// L'ARM7 deve restare fermo: il guest lo tiene in reset con ARMRST.
pub const EV_ARM_HOLD: u8 = 8;

/// Timer dell'AICA: contatore a 8 bit e divisore (Flycast, AicaTimer).
#[derive(Clone, Copy)]
pub struct Timer {
    pub count: u8,
    pub md: u8,
    pub step: u32,
}

impl Timer {
    fn new() -> Timer {
        Timer { count: 0, md: 0, step: 1 }
    }
}

pub struct Aica {
    /// Finestra grezza dei registri (32 KB).
    pub reg: [u8; REG_SIZE],
    pub timers: [Timer; 3],
    /// L'ARM7 ha un interrupt AICA in attesa.
    pub arm_interrupt: bool,
    /// Livello dell'interrupt per l'ARM7 (registro L).
    pub arm_level: u8,
    /// Il DMA interno e' stato richiesto.
    pub dma_pending: bool,
    /// Reset dell'ARM7 richiesti dal guest.
    pub arm_resets: u64,
    /// L'ARM7 e' tenuto in reset dal guest (ARMRST bit 0).
    pub arm_hold: bool,
}

impl Aica {
    pub fn new() -> Aica {
        Aica {
            reg: [0; REG_SIZE],
            timers: [Timer::new(), Timer::new(), Timer::new()],
            arm_interrupt: false,
            arm_level: 0,
            dma_pending: false,
            arm_resets: 0,
            // L'ARM7 parte fermo: lo avvia il rilascio di ARMRST (bit 0 = 0),
            // come in dc-recomp (kArmRst: value == 1 tiene in reset).
            arm_hold: true,
        }
    }

    /// Offset di un accesso: la finestra e' di 32 KB e un accesso non puo'
    /// uscire dal fondo.
    fn offset_for(&self, off: u32, size: usize) -> usize {
        let o = (off & 0x7FFF) as usize;
        if o + size > REG_SIZE {
            REG_SIZE - size
        } else {
            o
        }
    }

    /// Valore grezzo di un registro a 32 bit.
    pub fn raw32(&self, off: u32) -> u32 {
        let o = self.offset_for(off, 4);
        u32::from_le_bytes([self.reg[o], self.reg[o + 1], self.reg[o + 2], self.reg[o + 3]])
    }

    fn set_raw32(&mut self, off: u32, value: u32) {
        let o = (off & 0x7FFF) as usize;
        self.reg[o..o + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn set_bit(&mut self, off: u32, bit: u32) {
        let value = self.raw32(off) | (1 << bit);
        self.set_raw32(off, value);
    }

    fn clear_bits(&mut self, off: u32, mask: u32) {
        let value = self.raw32(off) & !mask;
        self.set_raw32(off, value);
    }

    /// Registro MCIEB: le fonti di interrupt abilitate verso lo SH4.
    pub fn mcieb(&self) -> u32 {
        self.raw32(MCIEB)
    }

    /// Registro MCIPD: gli interrupt in attesa verso lo SH4.
    pub fn mcipd(&self) -> u32 {
        self.raw32(MCIPD)
    }

    /// Lettura dalla finestra dei registri (1, 2 o 4 byte).
    pub fn read(&self, off: u32, size: u32) -> u32 {
        let off = off & 0x7FFF;
        // Il registro L visto dall'ARM7 vale il livello dell'interrupt.
        if off == REG_L {
            return self.arm_level as u32;
        }
        // I timer restituiscono il conteggio corrente, non il valore
        // scritto (dc-recomp, Aica::read16: kTimerA).
        if off == TIMER_A || off == TIMER_B || off == TIMER_C {
            let index = ((off - TIMER_A) / 4) as usize;
            return (self.raw32(off) & 0x0700) | self.timers[index].count as u32;
        }
        let o = self.offset_for(off, size as usize);
        match size {
            1 => self.reg[o] as u32,
            2 => u16::from_le_bytes([self.reg[o], self.reg[o + 1]]) as u32,
            _ => {
                if off == ARMRST {
                    // ARMRST e VREG sono i due byte bassi di ARMRST.
                    return (self.raw32(VREG) << 8) | (self.raw32(ARMRST) & 0xFF);
                }
                u32::from_le_bytes([self.reg[o], self.reg[o + 1], self.reg[o + 2], self.reg[o + 3]])
            }
        }
    }

    /// Scrittura nella finestra dei registri; restituisce gli eventi da
    /// propagare a chi gestisce l'hardware.
    pub fn write(&mut self, off: u32, size: u32, value: u32) -> u8 {
        let off = off & 0x7FFF;
        match off {
            SCIEB => {
                self.set_raw32(SCIEB, value & 0x7FF);
                self.update_arm();
                0
            }
            SCIPD => {
                // Gli altri bit sono read-only: si puo' scrivere solo SCPU.
                if value & (1 << 5) != 0 {
                    self.set_bit(SCIPD, 5);
                    self.update_arm();
                }
                0
            }
            SCIRE => {
                // Scrivere 1 cancella il bit corrispondente di SCIPD.
                self.clear_bits(SCIPD, value);
                self.update_arm();
                0
            }
            MCIEB => {
                self.set_raw32(MCIEB, value & 0x7FF);
                self.update_sh4()
            }
            MCIPD => {
                if value & (1 << 5) != 0 {
                    self.set_bit(MCIPD, 5);
                    self.update_sh4()
                } else {
                    0
                }
            }
            MCIRE => {
                self.clear_bits(MCIPD, value);
                self.update_sh4()
            }
            TIMER_A | TIMER_B | TIMER_C => {
                self.write_raw(off, size, value);
                self.timer_write(((off - TIMER_A) / 4) as usize);
                0
            }
            DMA_CTRL => {
                self.write_raw(off, size, value);
                self.dma_pending = true;
                EV_DMA
            }
            ARMRST => {
                self.write_raw(off, size, value);
                // Bit 0: 1 tiene l'ARM7 in reset, 0 lo rilascia (dc-recomp,
                // Aica::reg_write: kArmRst).
                let hold = value & 1 != 0;
                if hold != self.arm_hold {
                    self.arm_hold = hold;
                    if hold {
                        EV_ARM_HOLD
                    } else {
                        self.arm_resets += 1;
                        EV_ARM_RESET
                    }
                } else {
                    0
                }
            }
            REG_M => {
                self.write_raw(off, size, value);
                // Il bit 0 accetta l'interrupt in attesa.
                if value & 1 != 0 {
                    self.arm_interrupt = false;
                }
                0
            }
            _ => {
                self.write_raw(off, size, value);
                0
            }
        }
    }

    fn write_raw(&mut self, off: u32, size: u32, value: u32) {
        let o = self.offset_for(off, size as usize);
        match size {
            1 => self.reg[o] = value as u8,
            2 => self.reg[o..o + 2].copy_from_slice(&(value as u16).to_le_bytes()),
            _ => self.reg[o..o + 4].copy_from_slice(&value.to_le_bytes()),
        }
    }

    /// Il divisore del timer e' stato cambiato: il passo si riallinea.
    fn timer_write(&mut self, index: usize) {
        let value = self.raw32(TIMER_A + 4 * index as u32);
        let md = ((value >> 8) & 7) as u8;
        let timer = &mut self.timers[index];
        if md != timer.md {
            timer.md = md;
            timer.step = 1u32 << md;
        }
    }

    /// Ricalcola l'interrupt in attesa per l'ARM7 (SCIEB & SCIPD).
    fn update_arm(&mut self) {
        let pending = self.raw32(SCIEB) & self.raw32(SCIPD) & 0x7FF;
        // La linea di interrupt segue le sorgenti in attesa: quando il
        // driver del suono le acknowledge (SCIRE) la linea va deassertata,
        // altrimenti l'ARM7 ripeterebbe il handler all'infinito
        // (Flycast, core/hw/arm7/arm_mem.cpp: interruptChange).
        self.arm_interrupt = pending != 0;
        self.arm_level = if pending != 0 { self.level(pending) } else { 0 };
    }

    /// Livello L del primo interrupt in attesa (SCILV0/1/2).
    fn level(&self, pending: u32) -> u8 {
        for bit in 0..11u32 {
            if pending & (1 << bit) != 0 {
                let mut level = 0;
                if self.raw32(SCILV0) & (1 << bit) != 0 {
                    level |= 1;
                }
                if self.raw32(SCILV1) & (1 << bit) != 0 {
                    level |= 2;
                }
                if self.raw32(SCILV2) & (1 << bit) != 0 {
                    level |= 4;
                }
                return level;
            }
        }
        0
    }

    /// Se un interrupt AICA e' abilitato verso la SH4 va consegnato.
    fn update_sh4(&mut self) -> u8 {
        if self.raw32(MCIEB) & self.raw32(MCIPD) & 0x7FF != 0 {
            EV_SH4_IRQ
        } else {
            0
        }
    }

    /// Un campione audio: i timer avanzano e si segnala la fine del campione.
    pub fn tick_sample(&mut self) -> u8 {
        for index in 0..3 {
            self.step_timer(index);
        }
        self.set_bit(SCIPD, 10);
        self.set_bit(MCIPD, 10);
        self.update_arm();
        self.update_sh4()
    }

    fn step_timer(&mut self, index: usize) {
        let timer = &mut self.timers[index];
        if timer.step == 0 {
            timer.step = 1;
        }
        timer.step -= 1;
        if timer.step == 0 {
            timer.step = 1u32 << timer.md;
            timer.count = timer.count.wrapping_add(1);
            if timer.count == 0 {
                // Overflow: il timer segnala il suo interrupt (TimerA=6).
                let bit = 6 + index as u32;
                self.set_bit(SCIPD, bit);
                self.set_bit(MCIPD, bit);
            }
        }
    }

    /// Fine del DMA interno: DEXE torna a zero e arriva l'interrupt.
    pub fn dma_done(&mut self) -> u8 {
        let ctrl = self.raw32(DMA_CTRL);
        self.set_raw32(DMA_CTRL, ctrl & !1);
        self.set_bit(MCIPD, 4);
        self.set_bit(SCIPD, 4);
        self.update_arm();
        self.update_sh4()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Il campione audio deve alzare l'interrupt AICA verso la SH4.
    #[test]
    fn il_campione_alza_l_interrupt_aica_verso_lo_sh4() {
        let mut a = Aica::new();
        a.write(MCIEB, 4, 1 << 10);
        assert_eq!(a.tick_sample() & EV_SH4_IRQ, EV_SH4_IRQ);
    }

    /// Scrivere ARMRST riavvia l'ARM7.
    #[test]
    fn armrst_riavvia_l_arm7() {
        let mut a = Aica::new();
        assert_eq!(a.write(ARMRST, 1, 0), EV_ARM_RESET);
        assert_eq!(a.arm_resets, 1);
    }

    /// ARMRST=1 tiene l'ARM7 fermo, ARMRST=0 lo rilascia.
    #[test]
    fn armrst_uno_ferma_e_zero_rilascia_l_arm7() {
        let mut a = Aica::new();
        // All'inizio l'ARM7 e' fermo: ARMRST=1 non cambia niente.
        assert_eq!(a.write(ARMRST, 1, 1), 0);
        assert_eq!(a.write(ARMRST, 1, 0), EV_ARM_RESET);
        // Una seconda scrittura identica non riavvia l'ARM7.
        assert_eq!(a.write(ARMRST, 1, 0), 0);
    }

    /// La linea di interrupt verso l'ARM7 va deassertata quando il driver
    /// acknowledge la sorgente: altrimenti l'ARM7 ripeterebbe il handler.
    #[test]
    fn scire_deasserta_l_interrupt_arm7() {
        let mut a = Aica::new();
        a.write(SCIEB, 4, 1 << 6);
        for _ in 0..256 {
            a.tick_sample();
        }
        assert!(a.arm_interrupt);
        a.write(SCIRE, 4, 1 << 6);
        assert!(!a.arm_interrupt);
    }

    /// SCIPD si cancella scrivendo 1 in SCIRE.
    #[test]
    fn scire_cancella_i_bit_di_scipd() {
        let mut a = Aica::new();
        a.write(SCIEB, 4, 0x7FF);
        a.tick_sample();
        assert_ne!(a.raw32(SCIPD) & (1 << 10), 0);
        a.write(SCIRE, 4, 1 << 10);
        assert_eq!(a.raw32(SCIPD) & (1 << 10), 0);
    }
}
