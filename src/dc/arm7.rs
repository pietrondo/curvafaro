// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// codifica delle istruzioni ARM7TDMI e spazio di indirizzamento dell'ARM7.
//! Derivato anche da: bwalsh321/dc-recomp (https://github.com/bwalsh321/dc-recomp) -
//! GPL-2.0 - campi del CPSR nella MSR, vettore del FIQ e indirizzo di ritorno,
//! ripristino del CPSR dal SPSR con LDM e PC (S=1) e banchi di registro FIQ.
//! Interprete ARM7TDMI in modalita' ARM: serve per il programma del suono
//! Sega che il gioco copia nella wave memory dell'AICA.
//!
//! Copre il sottoinsieme usato da quel programma: elaborazione dati
//! (immediati e registri, con shift), load/store (byte, halfword, word, con
//! pre/post indicizzamento), trasferimenti multipli, branch (B, BL, BX),
//! moltiplicazioni, MRS/MSR. Un'istruzione non riconosciuta ferma l'ARM7 e
//! viene contata.

use crate::dc::mem::Memory;

/// Vettore del FIQ dell'ARM7.
const FIQ_VECTOR: u32 = 0x0000_001C;

/// Fixed-size 64-entry ring buffer of recent ARM7 PCs (zero heap churn).
#[derive(Clone)]
pub struct ArmPcRing {
    buf: [u32; 64],
    head: usize,
    len: usize,
}

impl ArmPcRing {
    pub fn new() -> Self {
        Self { buf: [0; 64], head: 0, len: 0 }
    }

    #[inline(always)]
    pub fn push(&mut self, pc: u32) {
        self.buf[self.head] = pc;
        self.head = (self.head + 1) & 63;
        if self.len < 64 {
            self.len += 1;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let start = if self.len < 64 { 0 } else { self.head };
        (0..self.len).map(move |i| self.buf[(start + i) & 63])
    }
}

pub struct Arm7 {
    /// Registri generali.
    pub r: [u32; 16],
    /// Flag N, Z, C, V (bit 31, 30, 29, 28).
    pub flags: u32,
    /// Interrupt veloci mascherati (bit 6 del CPSR).
    pub fiq_masked: bool,
    /// Interrupt normali mascherati (bit 7 del CPSR).
    pub irq_masked: bool,
    /// Program counter.
    pub pc: u32,
    /// L'ARM7 e' attivo: lo attiva il guest scrivendo ARMRST.
    pub enabled: bool,
    /// Istruzioni eseguite.
    pub instructions: u64,
    /// Istruzioni non riconosciute.
    pub undefined: u64,
    /// FIQ presi.
    pub fiqs: u64,
    /// Ultimo program counter eseguito.
    pub last_pc: u32,
    /// Istruzioni eseguite dall'ultimo campione audio.
    pub since_sample: u32,
    /// Istogramma dei PC: dice dove l'ARM7 passa il tempo.
    pub pc_hist: std::collections::BTreeMap<u32, u64>,
    /// Ultimi PC eseguiti: mostrano il cammino che porta fuori strada.
    pub pc_ring: ArmPcRing,
    /// CPSR salvato dall'ultima eccezione (FIQ): serve al ritorno.
    pub spsr: u32,
    /// Banco dei registri dell'altra modalita' (user/SVC <-> FIQ).
    bank: [u32; 16],
    /// Modalita' corrente del processore (0x13 = user, 0x11 = FIQ).
    mode: u32,
    /// Traccia delle prime istruzioni (SEGAGT_ARM7_TRACE).
    pub trace: bool,
    /// Istruzioni tracciate dall'ultimo reset.
    pub trace_count: u64,
    /// Quante istruzioni stampare per reset (SEGAGT_ARM7_TRACE=<n>).
    pub trace_limit: u64,
}

impl Arm7 {
    pub fn new() -> Arm7 {
        Arm7 {
            r: [0; 16],
            flags: 0,
            fiq_masked: true,
            irq_masked: true,
            pc: 0x0000_0000,
            spsr: 0x0000_0013,
            enabled: false,
            instructions: 0,
            undefined: 0,
            fiqs: 0,
            last_pc: 0,
            since_sample: 0,
            pc_hist: std::collections::BTreeMap::new(),
            bank: [0; 16],
            mode: 0x13,
            pc_ring: ArmPcRing::new(),
            trace: std::env::var_os("SEGAGT_ARM7_TRACE").is_some(),
            trace_limit: std::env::var("SEGAGT_ARM7_TRACE")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v > 0)
                .unwrap_or(200),
            trace_count: 0,
        }
    }

    /// Reset: l'ARM7 riparte dal programma del suono, come in Flycast
    /// (arm7.cpp, reset) e in dc-recomp (arm7.cpp, Cpu::reset): il programma
    /// sta a inizio wave memory e gli interrupt sono mascherati.
    pub fn reset(&mut self) {
        self.r = [0; 16];
        self.r[13] = 0x0300_7F00;
        self.bank = [0; 16];
        self.bank[13] = 0x0300_7F00;
        self.flags = 0;
        self.fiq_masked = true;
        self.irq_masked = true;
        self.pc = 0x0000_0000;
        self.spsr = 0x0000_0013;
        self.mode = 0x13;
        self.enabled = true;
        self.trace_count = 0;
    }

    /// Cambio di modalita': in modalita' FIQ (0x11) i registri r8-r14 hanno un
    /// banco separato (ARMv4T), mentre r0-r7 restano condivisi fra tutte le
    /// modalita'.
    fn set_mode(&mut self, mode: u32) {
        let fiq = mode == 0x11;
        if fiq != (self.mode == 0x11) {
            for reg in 8..15 {
                std::mem::swap(&mut self.r[reg], &mut self.bank[reg]);
            }
        }
        self.mode = mode;
    }

    #[inline]
    fn n(&self) -> bool {
        self.flags & (1 << 31) != 0
    }
    #[inline]
    fn z(&self) -> bool {
        self.flags & (1 << 30) != 0
    }
    #[inline]
    fn c(&self) -> bool {
        self.flags & (1 << 29) != 0
    }
    #[inline]
    fn v(&self) -> bool {
        self.flags & (1 << 28) != 0
    }

    fn set_flags(&mut self, n: bool, z: bool, c: bool, v: bool) {
        self.flags = (if n { 1 << 31 } else { 0 })
            | (if z { 1 << 30 } else { 0 })
            | (if c { 1 << 29 } else { 0 })
            | (if v { 1 << 28 } else { 0 });
    }

    /// Condizione dell'istruzione: se falsa l'istruzione viene saltata.
    fn condition(&self, cond: u32) -> bool {
        match cond {
            0 => self.z(),
            1 => !self.z(),
            2 => self.c(),
            3 => !self.c(),
            4 => self.n(),
            5 => !self.n(),
            6 => self.v(),
            7 => !self.v(),
            8 => self.c() && !self.z(),
            9 => !self.c() || self.z(),
            10 => self.n() == self.v(),
            11 => self.n() != self.v(),
            12 => !self.z() && self.n() == self.v(),
            13 => self.z() || self.n() != self.v(),
            14 => true,
            _ => false,
        }
    }

    /// Valore del CPSR letto con MRS.
    fn cpsr(&self) -> u32 {
        let mut cpsr = self.flags;
        if self.fiq_masked {
            cpsr |= 1 << 6;
        }
        if self.irq_masked {
            cpsr |= 1 << 7;
        }
        cpsr | self.mode
    }

    /// Ripristina flags e mascheramenti da un CPSR salvato.
    fn restore_cpsr(&mut self, value: u32) {
        self.flags = value & 0xFF00_0000;
        self.fiq_masked = value & (1 << 6) != 0;
        self.irq_masked = value & (1 << 7) != 0;
        // Il ripristino del CPSR riporta anche la modalita': con il ritorno
        // dal handler FIQ si torna al banco user/SVC.
        self.set_mode(value & 0x1F);
    }

    /// Advances the ARM7 by `count` instructions, fast-forwarding tight `B .`
    /// (`0xEAFF_FFFE`) idle loops while preserving 512-cycle AICA sample ticks
    /// and immediate FIQ wakeup.
    pub fn advance_steps(&mut self, mem: &mut Memory, mut count: u64) {
        if mem.arm_hold_pending {
            mem.arm_hold_pending = false;
            self.enabled = false;
        }
        if mem.arm_reset_pending {
            mem.arm_reset_pending = false;
            self.reset();
        }
        if !self.enabled || count == 0 {
            return;
        }
        while count > 0 {
            if !self.fiq_masked && mem.aica_regs.arm_interrupt {
                self.take_fiq();
                count -= 1;
                continue;
            }
            let pc = self.pc;
            let insn = mem.arm7_read32(pc);
            if insn == 0xEAFF_FFFE {
                let to_sample = 512u64.saturating_sub(self.since_sample as u64).max(1);
                let chunk = count.min(to_sample);
                self.instructions = self.instructions.wrapping_add(chunk);
                self.since_sample += chunk as u32;
                count -= chunk;
                if self.since_sample >= 512 {
                    self.since_sample -= 512;
                    mem.tick_aica_sample();
                }
                continue;
            }
            self.step_fetched(mem, pc, insn);
            count -= 1;
            if self.since_sample >= 512 {
                self.since_sample -= 512;
                mem.tick_aica_sample();
            }
            if !self.enabled {
                return;
            }
        }
    }

    /// Esegue un'istruzione ARM.
    pub fn step(&mut self, mem: &mut Memory) {
        if !self.enabled {
            return;
        }
        // L'AICA avvisa l'ARM7 con un FIQ quando SCIPD & SCIEB e' nonzero
        // (dc-recomp, Aica::update_arm_irq).
        if !self.fiq_masked && mem.aica_regs.arm_interrupt {
            self.take_fiq();
            return;
        }
        let pc = self.pc;
        let insn = mem.arm7_read32(pc);
        self.step_fetched(mem, pc, insn);
    }

    #[inline(always)]
    fn step_fetched(&mut self, mem: &mut Memory, pc: u32, insn: u32) {
        self.last_pc = pc;
        // r15 vale pc+8 durante l'istruzione: serve alle LDR/STR relative
        // al PC (dc-recomp, Cpu::run: r[15] = cur + 8).
        self.r[15] = pc.wrapping_add(8);
        // Sample PC histogram only when tracing is enabled; avoid BTreeMap
        // lookups on every 64th ARM7 step during normal gameplay.
        if (mem.hw_trace || self.trace) && (self.instructions & 63) == 0 && self.pc_hist.len() < 4096 {
            *self.pc_hist.entry(pc).or_insert(0) += 1;
        }
        self.pc_ring.push(pc);
        // Traccia opzionale delle prime istruzioni: serve a controllare a
        // mano la decodifica (SEGAGT_ARM7_TRACE).
        if self.trace && self.trace_count < self.trace_limit {
            eprintln!(
                "ARM7 pc=0x{pc:08x} insn=0x{insn:08x} r0=0x{:08x} r1=0x{:08x} r2=0x{:08x} r3=0x{:08x} r4=0x{:08x} r8=0x{:08x} r10=0x{:08x} r11=0x{:08x} r12=0x{:08x} r13=0x{:08x} r14=0x{:08x}",
                self.r[0], self.r[1], self.r[2], self.r[3], self.r[4], self.r[8], self.r[10],
                self.r[11], self.r[12], self.r[13], self.r[14]
            );
        }
        self.pc = pc.wrapping_add(4);
        self.instructions += 1;
        self.trace_count += 1;
        self.since_sample += 1;
        if !self.condition(insn >> 28) {
            return;
        }
        match (insn >> 25) & 7 {
            0 => self.zero_branch(insn, pc, mem),
            1 => self.data_processing(insn, true),
            2 | 3 => self.load_store(insn, mem),
            4 => self.block_transfer(insn, mem),
            5 => self.branch(insn, pc),
            7 => {
                // SWI: il suono si ferma, non e' un'istruzione che usiamo.
                self.undefined += 1;
                self.enabled = false;
            }
            _ => {
                self.undefined += 1;
                self.enabled = false;
            }
        }
    }

    /// Il FIQ salta al vettore 0x1C e torna con r14.
    fn take_fiq(&mut self) {
        self.spsr = self.cpsr();
        // Il FIQ porta il processore in modalita' FIQ: r8-r14 passano al banco
        // FIQ (ARMv4T), preservando SP_fiq gia' configurato.
        self.set_mode(0x11);
        self.r[14] = self.pc.wrapping_add(4);
        self.fiq_masked = true;
        self.pc = FIQ_VECTOR;
        self.fiqs += 1;
    }

    /// Codificazioni con bit 27-25 = 000: dati, moltiplicazioni, BX, MRS/MSR.
    fn zero_branch(&mut self, insn: u32, pc: u32, mem: &mut Memory) {
        // BX e BLX.
        if insn & 0x0FFF_FFF0 == 0x012F_FF10 || insn & 0x0FFF_FFF0 == 0x012F_FF30 {
            self.branch_exchange(insn, pc);
            return;
        }
        // MRS: 0x010F0000.
        if insn & 0x0FFF_0FF0 == 0x010F_0000 {
            self.mrs(insn);
            return;
        }
        // MSR: bit 21 alto distingue la scrittura dal caricamento.
        if insn & 0x0F80_0000 == 0x0100_0000 && insn & 0x0020_0000 != 0 {
            self.msr(insn);
            return;
        }
        match (insn >> 4) & 0xF {
            0b1001 => {
                // Bit 23 distinguishes 64-bit long multiply (`UMULL`/`SMULL`/etc.)
                // from 32-bit `MUL`/`MLA` (ARMv4T).
                if insn & 0x0080_0000 != 0 {
                    self.multiply_long(insn);
                } else {
                    self.multiply(insn);
                }
            }
            // Halfword / signed-byte / signed-halfword transfers (`LDRH`/`STRH`,
            // `LDRSB`, `LDRSH`) regardless of the `U` (bit 23) sign bit.
            0b1011 | 0b1101 | 0b1111 => self.halfword_transfer(insn, mem),
            _ => self.data_processing(insn, false),
        }
    }

    /// Elaborazione dati: opcode nei bit 21-24, operando 2 immediato o
    /// registro con shift.
    fn data_processing(&mut self, insn: u32, immediate: bool) {
        let rn = ((insn >> 16) & 0xF) as usize;
        let rd = ((insn >> 12) & 0xF) as usize;
        let set = insn & 0x0010_0000 != 0;
        let opcode = (insn >> 21) & 0xF;
        let a = self.r[rn];
        let carry_in = self.c();
        let (b, shift_carry) = if immediate {
            let rot = ((insn >> 8) & 0xF) * 2;
            let value = insn & 0xFF;
            let rotated = value.rotate_right(rot);
            (rotated, rotated & 0x8000_0000 != 0)
        } else {
            let rm = (insn & 0xF) as usize;
            let kind = (insn >> 5) & 3;
            let amount = (insn >> 7) & 0x1F;
            let amount = if amount == 0 && kind != 0 { 1 } else { amount };
            self.shift(self.r[rm], amount, kind, carry_in)
        };
        let (result, c_flag, v_flag) = match opcode {
            0x0 => (a & b, shift_carry, self.v()),
            0x1 => (a ^ b, shift_carry, self.v()),
            // SUB e RSB: carry in 1 (a + ~b + 1), come in dc-recomp.
            0x2 => self.add_with_carry(a, !b, true),
            0x3 => self.add_with_carry(b, !a, true),
            // ADD e CMN: carry in 0.
            0x4 => self.add_with_carry(a, b, false),
            // ADC prende il carry corrente.
            0x5 => self.add_with_carry(a, b, carry_in),
            // SBC e RSC: carry in negato.
            0x6 => self.add_with_carry(a, !b, carry_in),
            0x7 => self.add_with_carry(b, !a, carry_in),
            0x8 => (a & b, shift_carry, self.v()),
            0x9 => (a ^ b, shift_carry, self.v()),
            0xA => self.add_with_carry(a, !b, true),
            0xB => self.add_with_carry(a, b, false),
            0xC => (a | b, shift_carry, self.v()),
            0xD => (b, shift_carry, self.v()),
            0xE => (a & !b, shift_carry, self.v()),
            _ => (!b, shift_carry, self.v()),
        };
        let writes = !matches!(opcode, 0x8 | 0x9 | 0xA | 0xB);
        if writes && rd == 15 {
            // Scrittura su PC: il ritorno da un'eccezione (SUBS pc, lr, #4)
            // ripristina anche il CPSR.
            if set {
                self.restore_cpsr(self.spsr);
            }
            self.pc = result & !3;
        } else if writes {
            self.r[rd] = result;
        }
        if set {
            self.set_flags(
                result & 0x8000_0000 != 0,
                result == 0,
                c_flag,
                v_flag,
            );
        }
    }

    /// Somma con carry: ritorna risultato, carry e overflow.
    fn add_with_carry(&self, a: u32, b: u32, carry: bool) -> (u32, bool, bool) {
        let carry = u64::from(carry);
        let sum = u64::from(a) + u64::from(b) + carry;
        let result = sum as u32;
        let overflow = (!(a ^ b) & (a ^ result)) & 0x8000_0000 != 0;
        (result, sum > u64::from(u32::MAX), overflow)
    }

    /// Shift di un valore: LSL, LSR, ASR, ROR/RRX.
    fn shift(&self, value: u32, amount: u32, kind: u32, carry_in: bool) -> (u32, bool) {
        match kind {
            0 => {
                if amount == 0 {
                    (value, carry_in)
                } else if amount < 32 {
                    (value << amount, value & (1 << (32 - amount)) != 0)
                } else if amount == 32 {
                    (0, value & 1 != 0)
                } else {
                    (0, false)
                }
            }
            1 => {
                if amount == 0 {
                    (value, carry_in)
                } else if amount < 32 {
                    (value >> amount, value & (1 << (amount - 1)) != 0)
                } else if amount == 32 {
                    (0, value & 0x8000_0000 != 0)
                } else {
                    (0, false)
                }
            }
            2 => {
                let shifted = ((value as i32) >> amount.min(31)) as u32;
                let carry = if amount == 0 {
                    carry_in
                } else if amount < 32 {
                    value & (1 << (amount - 1)) != 0
                } else {
                    value & 0x8000_0000 != 0
                };
                (shifted, carry)
            }
            _ => {
                if amount == 0 {
                    // RRX: rotazione a destra di un bit con carry.
                    let carry = value & 1 != 0;
                    ((value >> 1) | (if carry_in { 0x8000_0000 } else { 0 }), carry)
                } else {
                    let amount = amount % 32;
                    if amount == 0 {
                        (value, value & 0x8000_0000 != 0)
                    } else {
                        (value.rotate_right(amount), value & (1 << (amount - 1)) != 0)
                    }
                }
            }
        }
    }

    /// Load e store con indirizzamento a offset immediato o da registro.
    fn load_store(&mut self, insn: u32, mem: &mut Memory) {
        let rn = ((insn >> 16) & 0xF) as usize;
        let rd = ((insn >> 12) & 0xF) as usize;
        let pre = insn & 0x0100_0000 != 0;
        let up = insn & 0x0080_0000 != 0;
        let byte = insn & 0x0040_0000 != 0;
        let writeback = insn & 0x0020_0000 != 0;
        let load = insn & 0x0010_0000 != 0;
        let offset = if insn & 0x0200_0000 != 0 {
            let rm = (insn & 0xF) as usize;
            let kind = (insn >> 5) & 3;
            let amount = (insn >> 7) & 0x1F;
            let amount = if amount == 0 && (kind == 1 || kind == 2) {
                32
            } else {
                amount
            };
            self.shift(self.r[rm], amount, kind, self.c()).0
        } else {
            insn & 0xFFF
        };
        let base = self.r[rn];
        let addr = if up {
            base.wrapping_add(offset)
        } else {
            base.wrapping_sub(offset)
        };
        let ea = if pre { addr } else { base };
        if load {
            let value = if byte {
                mem.arm7_read8(ea) as u32
            } else {
                mem.arm7_read32(ea)
            };
            if rd == 15 {
                self.pc = value & !3;
            } else {
                self.r[rd] = value;
            }
        } else {
            let value = self.r[rd];
            if byte {
                mem.arm7_write8(ea, value as u8);
            } else {
                mem.arm7_write32(ea, value);
            }
        }
        if !pre || writeback {
            self.r[rn] = addr;
        }
    }

    /// Load e store di mezze parole e di byte con segno.
    fn halfword_transfer(&mut self, insn: u32, mem: &mut Memory) {
        let rn = ((insn >> 16) & 0xF) as usize;
        let rd = ((insn >> 12) & 0xF) as usize;
        let pre = insn & 0x0100_0000 != 0;
        let up = insn & 0x0080_0000 != 0;
        let writeback = insn & 0x0020_0000 != 0;
        let load = insn & 0x0010_0000 != 0;
        // I bit 7-4 dicono la grandezza: 1011 mezza parola, 1101 byte con
        // segno, 1111 mezza parola con segno.
        let kind = (insn >> 4) & 0xF;
        // Bit 22 (`I`) selects 8-bit immediate offset (hi nibble in 11:8,
        // lo nibble in 3:0) vs register offset (`Rm` in 3:0) — ARMv4T A5.3.
        let immediate_form = insn & 0x0040_0000 != 0;
        let offset = if immediate_form {
            ((insn >> 4) & 0xF0) | (insn & 0x0F)
        } else {
            self.r[(insn & 0xF) as usize]
        };
        let base = self.r[rn];
        let addr = if up {
            base.wrapping_add(offset)
        } else {
            base.wrapping_sub(offset)
        };
        let ea = if pre { addr } else { base };
        if load {
            let value = match kind {
                0b1011 => mem.arm7_read16(ea) as u32,
                0b1101 => mem.arm7_read8(ea) as i8 as i32 as u32,
                _ => mem.arm7_read16(ea) as i16 as i32 as u32,
            };
            if rd == 15 {
                self.pc = value & !3;
            } else {
                self.r[rd] = value;
            }
        } else {
            let value = self.r[rd];
            if kind == 0b1011 {
                mem.arm7_write16(ea, value as u16);
            } else {
                mem.arm7_write8(ea, value as u8);
            }
        }
        if !pre || writeback {
            self.r[rn] = addr;
        }
    }

    /// Trasferimento multiplo di registri.
    fn block_transfer(&mut self, insn: u32, mem: &mut Memory) {
        let rn = ((insn >> 16) & 0xF) as usize;
        let pre = insn & 0x0100_0000 != 0;
        let up = insn & 0x0080_0000 != 0;
        let writeback = insn & 0x0020_0000 != 0;
        let load = insn & 0x0010_0000 != 0;
        // Bit S (22): con il PC nella lista il ritorno dall'eccezione
        // ripristina anche il CPSR dal SPSR (ARMv4T, LDM con S=1).
        let restore = insn & 0x0040_0000 != 0;
        let list = insn & 0xFFFF;
        let count = list.count_ones();
        let base = self.r[rn];
        let mut addr = match (up, pre) {
            (true, false) => base,
            (true, true) => base.wrapping_add(4),
            (false, false) => base.wrapping_sub(4 * count).wrapping_add(4),
            (false, true) => base.wrapping_sub(4 * count),
        };
        let mut loaded_pc = None;
        for reg in 0..16 {
            if list & (1 << reg) == 0 {
                continue;
            }
            if load {
                let value = mem.arm7_read32(addr);
                if reg == 15 {
                    loaded_pc = Some(value & !3);
                } else {
                    self.r[reg] = value;
                }
            } else {
                let value = if reg == 15 {
                    self.r[15].wrapping_add(4)
                } else {
                    self.r[reg]
                };
                mem.arm7_write32(addr, value);
            }
            addr = addr.wrapping_add(4);
        }
        if writeback && !(load && (list & (1 << rn)) != 0) {
            self.r[rn] = if up {
                base.wrapping_add(4 * count)
            } else {
                base.wrapping_sub(4 * count)
            };
        }
        if let Some(next_pc) = loaded_pc {
            self.pc = next_pc;
            if restore {
                self.restore_cpsr(self.spsr);
            }
        }
    }

    /// Branch e link.
    fn branch(&mut self, insn: u32, pc: u32) {
        // Il salto e' relativo a PC+8 e l'offset e' con segno: i 24 bit
        // vanno estesi con il segno.
        let offset = ((insn & 0x00FF_FFFF) as i32) << 8 >> 8;
        let delta = offset.wrapping_shl(2);
        let target = (pc.wrapping_add(8) as i32).wrapping_add(delta) as u32;
        if insn & 0x0100_0000 != 0 {
            self.r[14] = pc.wrapping_add(4);
        }
        self.pc = target;
    }

    /// BX e BLX: il salto va all'indirizzo letto da un registro.
    fn branch_exchange(&mut self, insn: u32, pc: u32) {
        let target = self.r[(insn & 0xF) as usize] & !1;
        if insn & 0x0100_0000 != 0 {
            self.r[14] = pc.wrapping_add(4);
        }
        self.pc = target;
    }

    /// MUL e MLA.
    fn multiply(&mut self, insn: u32) {
        let rd = ((insn >> 16) & 0xF) as usize;
        let rn = ((insn >> 12) & 0xF) as usize;
        let rm = ((insn >> 8) & 0xF) as usize;
        let rs = (insn & 0xF) as usize;
        let product = self.r[rs].wrapping_mul(self.r[rm]);
        let result = if insn & 0x0020_0000 != 0 {
            product.wrapping_add(self.r[rn])
        } else {
            product
        };
        self.r[rd] = result;
        if insn & 0x0010_0000 != 0 {
            self.set_flags(
                result & 0x8000_0000 != 0,
                result == 0,
                self.c(),
                self.v(),
            );
        }
    }

    /// Moltiplicazioni a 64 bit (UMULL e SMULL).
    fn multiply_long(&mut self, insn: u32) {
        let rd_hi = ((insn >> 16) & 0xF) as usize;
        let rd_lo = ((insn >> 12) & 0xF) as usize;
        let rm = ((insn >> 8) & 0xF) as usize;
        let rs = (insn & 0xF) as usize;
        let product = if insn & 0x0040_0000 != 0 {
            (self.r[rs] as i32 as i64).wrapping_mul(self.r[rm] as i32 as i64) as u64
        } else {
            u64::from(self.r[rs]).wrapping_mul(u64::from(self.r[rm]))
        };
        self.r[rd_lo] = product as u32;
        self.r[rd_hi] = (product >> 32) as u32;
    }

    /// Lettura del CPSR.
    fn mrs(&mut self, insn: u32) {
        let rd = ((insn >> 12) & 0xF) as usize;
        self.r[rd] = if insn & (1 << 22) != 0 {
            self.spsr
        } else {
            self.cpsr()
        };
    }

    /// Scrittura del CPSR o dello SPSR: i bit 19-16 scelgono i campi
    /// (NZCV, GE, modo, controllo), come in dc-recomp (Cpu::psr_transfer).
    /// Il campo "controllo" (bit 16) contiene I (bit 7) e F (bit 6).
    fn msr(&mut self, insn: u32) {
        let value = if insn & 0x0200_0000 != 0 {
            let rot = ((insn >> 8) & 0xF) * 2;
            (insn & 0xFF).rotate_right(rot)
        } else {
            self.r[(insn & 0xF) as usize]
        };
        let to_spsr = insn & (1 << 22) != 0;
        if insn & (1 << 19) != 0 {
            // N, Z, C e V.
            self.flags = (self.flags & 0x00FF_FFFF) | (value & 0xFF00_0000);
        }
        if insn & (1 << 16) != 0 {
            // I e F: i mascheramenti degli interrupt.
            self.fiq_masked = value & (1 << 6) != 0;
            self.irq_masked = value & (1 << 7) != 0;
        }
        if to_spsr {
            self.spsr = (self.spsr & 0xFF00_00FF) | (value & 0xFF00_00FF);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un piccolo programma ARM: mov r0,#1 ; str r0,[r1].
    #[test]
    fn arm7_esegue_mov_e_str() {
        let mut mem = Memory::new();
        mem.arm7_write32(0x0000_0000, 0xE3A0_0001);
        mem.arm7_write32(0x0000_0004, 0xE581_0000);
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.r[1] = 0x0001_0000;
        arm7.step(&mut mem);
        arm7.step(&mut mem);
        assert_eq!(mem.arm7_read32(0x0001_0000), 1);
        assert_eq!(arm7.instructions, 2);
        assert_eq!(arm7.undefined, 0);
    }

    /// Store a parola con offset immediato: la forma post-indicizzata
    /// (P=0) scrive alla base e aggiorna il registro base, la pre-indicizzata
    /// (P=1, W=0) scrive a base+offset e lascia la base com'e'.
    #[test]
    fn str_immediato_post_e_pre_indicizzato() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.r[0] = 0x1234_5678;
        // STR r0, [r12, #4] post-indicizzato (P=0).
        mem.arm7_write32(0x0000_0000, 0xE48C_0004);
        arm7.r[12] = 0x0000_1000;
        arm7.step(&mut mem);
        assert_eq!(mem.arm7_read32(0x0000_1000), 0x1234_5678);
        assert_eq!(arm7.r[12], 0x0000_1004, "il post-indicizzato aggiorna il base");
        // STR r0, [r12, #4] pre-indicizzato (P=1).
        mem.arm7_write32(0x0000_0000, 0xE58C_0004);
        arm7.pc = 0x0000_0000;
        arm7.r[12] = 0x0000_1000;
        arm7.step(&mut mem);
        assert_eq!(mem.arm7_read32(0x0000_1004), 0x1234_5678);
        assert_eq!(arm7.r[12], 0x0000_1000, "il pre-indicizzato non tocca il base");
    }

    /// Un branch all'indietro deve tornare al programma.
    #[test]
    fn arm7_gestisce_i_branch() {
        let mut mem = Memory::new();
        // b -1 (salta l'istruzione successiva) e poi mov r0,#7
        mem.arm7_write32(0x0000_0000, 0xEAFF_FFFF);
        mem.arm7_write32(0x0000_0004, 0xE3A0_0007);
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.step(&mut mem);
        assert_eq!(arm7.last_pc, 0x0000_0000);
        arm7.step(&mut mem);
        assert_eq!(arm7.r[0], 7);
    }

    /// MSR CPSR_c deve poter togliere la maschera del FIQ: senza questo
    /// l'ARM7 non serve mai l'interrupt dell'AICA (dc-recomp, psr_transfer).
    #[test]
    fn msr_toglie_la_maschera_del_fiq() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        // MSR CPSR_c, r0 con r0 = 0: I e F azzerati.
        mem.arm7_write32(0x0000_0000, 0xE121_0000);
        arm7.r[0] = 0;
        arm7.step(&mut mem);
        assert!(!arm7.fiq_masked);
        assert!(!arm7.irq_masked);
    }

    /// Il ritorno dal FIQ (SUBS pc, lr, #4) ripristina il PC e le maschere.
    #[test]
    fn il_ritorno_dal_fiq_ripristina_le_maschere() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.fiq_masked = false;
        mem.aica_regs.arm_interrupt = true;
        arm7.step(&mut mem);
        assert_eq!(arm7.pc, FIQ_VECTOR);
        // SUBS pc, lr, #4
        mem.arm7_write32(FIQ_VECTOR, 0xE25E_F004);
        arm7.step(&mut mem);
        assert!(!arm7.fiq_masked);
        assert_eq!(arm7.pc, 0);
    }

    /// SUB deve sottrarre uno, indipendentemente dal carry.
    #[test]
    fn sub_sottrae_uno_anche_con_carry_attivo() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        // SUBS r0, r1, #1 con r1 = 3 e carry attivo.
        mem.arm7_write32(0x0000_0000, 0xE251_0001);
        arm7.r[1] = 3;
        arm7.flags |= 1 << 29;
        arm7.step(&mut mem);
        assert_eq!(arm7.r[0], 2);
        // Il contatore deve arrivare a zero: la Z si alza.
        mem.arm7_write32(0x0000_0004, 0xE252_2001);
        arm7.r[2] = 1;
        arm7.step(&mut mem);
        assert_eq!(arm7.r[2], 0);
        assert!(arm7.z());
    }

    /// Una LDR relativa al PC deve leggere dalla parola giusta: r15 vale
    /// pc+8 durante l'istruzione.
    #[test]
    fn ldr_relativa_al_pc_legge_dalla_parola_giusta() {
        let mut mem = Memory::new();
        // LDR r1, [pc, #4] a 0x00: la parola letta e' quella a 0x0C.
        mem.arm7_write32(0x0000_0000, 0xE59F_1004);
        mem.arm7_write32(0x0000_000C, 0x1234_5678);
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.step(&mut mem);
        assert_eq!(arm7.r[1], 0x1234_5678);
    }

    /// LDM con il PC nella lista e il bit S ripristina il CPSR dal SPSR:
    /// e' cosi' che il driver del suono Sega GT torna dal handler FIQ con
    /// il FIQ di nuovo abilitato e puo' ricevere il timer A.
    #[test]
    fn ldm_con_pc_ripristina_il_cpsr() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.fiq_masked = false;
        mem.aica_regs.arm_interrupt = true;
        arm7.step(&mut mem);
        assert!(arm7.fiq_masked);
        // LDMIA sp!, {pc} con S=1: nel vettore c'e' l'indirizzo di ritorno,
        /// sullo stack del banco FIQ.
        mem.arm7_write32(FIQ_VECTOR, 0xE8FD_8000);
        mem.arm7_write32(0x0300_7F00, 0x0000_0020);
        arm7.step(&mut mem);
        assert_eq!(arm7.pc, 0x0000_0020);
        assert!(!arm7.fiq_masked);
    }

    /// Il FIQ mette il processore in modalita' FIQ: i registri r8-r14 e
    /// r13/r14 hanno un banco separato, cosi' l'handler non sporca quelli
    /// del programma principale.
    #[test]
    fn il_fiq_usa_un_banco_di_registri_separato() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.r[13] = 0x0000_1234;
        arm7.r[14] = 0x0000_5678;
        arm7.fiq_masked = false;
        mem.aica_regs.arm_interrupt = true;
        arm7.step(&mut mem);
        // Nel banco FIQ r14 e' l'indirizzo di ritorno, non piu' 0x5678.
        assert_eq!(arm7.r[14], 0x0000_0004);
        // Il ritorno dal handler (SUBS pc, lr, #4) riporta il banco user.
        mem.arm7_write32(FIQ_VECTOR, 0xE25E_F004);
        arm7.step(&mut mem);
        assert_eq!(arm7.r[13], 0x0000_1234);
        assert_eq!(arm7.r[14], 0x0000_5678);
    }

    /// Il ritorno dal FIQ con LDMIA sp!, {pc}^ (S=1, W=1) deve aggiornare il
    /// solo SP_fiq prima di cambiare banco: scrivere il writeback dopo
    /// restore_cpsr corrompe SP_svc con lo stack del FIQ.
    #[test]
    fn ldm_fiq_return_writeback_preserves_svc_sp() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.r[13] = 0x0000_B000;
        arm7.fiq_masked = false;
        mem.aica_regs.arm_interrupt = true;

        // Enter FIQ at 0x1C.
        arm7.step(&mut mem);
        assert_eq!(arm7.pc, FIQ_VECTOR);
        // FIQ sets its own stack to 0x03AC, pushes return address 0x2000 at 0x03A8,
        // and returns via LDMIA sp!, {pc}^ (0xE8FD_8000).
        arm7.r[13] = 0x0000_03A8;
        mem.arm7_write32(0x0000_03A8, 0x0000_2000);
        mem.arm7_write32(FIQ_VECTOR, 0xE8FD_8000);
        arm7.step(&mut mem);

        assert_eq!(arm7.pc, 0x0000_2000);
        assert!(!arm7.fiq_masked);
        assert_eq!(arm7.r[13], 0x0000_B000, "SVC sp must not be clobbered by FIQ writeback");
    }

    #[test]
    fn fiq_banks_only_r8_to_r14_and_shares_r0_to_r7() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        arm7.r[0] = 0x1111_2222;
        arm7.r[8] = 0x8888_9999;
        arm7.fiq_masked = false;
        mem.aica_regs.arm_interrupt = true;

        arm7.step(&mut mem);
        assert_eq!(arm7.r[0], 0x1111_2222, "r0..r7 are shared across SVC and FIQ");
        assert_ne!(arm7.r[8], 0x8888_9999, "r8..r14 are banked in FIQ");
    }

    #[test]
    fn block_transfer_respects_pre_index_bit_for_ldmda() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        // LDMDA sp, {pc}^ (0xE85D_8000): P=0, U=0, S=1, W=0, L=1 -> reads [sp] directly.
        arm7.fiq_masked = false;
        mem.aica_regs.arm_interrupt = true;
        arm7.step(&mut mem);
        arm7.r[13] = 0x0000_0240;
        mem.arm7_write32(0x0000_0240, 0x0000_1234);
        mem.arm7_write32(FIQ_VECTOR, 0xE85D_8000);
        arm7.step(&mut mem);
        assert_eq!(arm7.pc, 0x0000_1234);
    }

    #[test]
    fn strh_ldrh_positive_immediate_offset_and_scaled_strb() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        // STRH r1, [r0, #0x24] (U=1, P=1, I=1, W=0, L=0, imm=0x24 -> 0xE1C0_12B4)
        arm7.r[0] = 0x0000_0200;
        arm7.r[1] = 0x0F1F;
        mem.arm7_write32(0x0000_0000, 0xE1C0_12B4);
        arm7.step(&mut mem);
        assert_eq!(mem.arm7_read16(0x0000_0224), 0x0F1F);

        // LDRH r2, [r0, #0x24] (U=1, P=1, I=1, W=0, L=1 -> 0xE1D0_22B4)
        mem.arm7_write32(0x0000_0004, 0xE1D0_22B4);
        arm7.step(&mut mem);
        assert_eq!(arm7.r[2], 0x0F1F);

        // STRB r3, [r0, r4, lsl #7] (0xE780_3384): 0x200 + (2 << 7) = 0x300
        arm7.r[3] = 0x5A;
        arm7.r[4] = 2;
        mem.arm7_write32(0x0000_0008, 0xE7C0_3384);
        arm7.step(&mut mem);
        assert_eq!(mem.arm7_read8(0x0000_0300), 0x5A);
    }

    /// Il FIQ dell'AICA deve portare l'ARM7 al vettore 0x1C.
    #[test]
    fn il_fiq_aica_porta_al_vettore() {
        let mut mem = Memory::new();
        let mut arm7 = Arm7::new();
        arm7.reset();
        // Il programma abilita i FIQ e aspetta: mrs/msr al posto di un nop.
        mem.arm7_write32(0x0000_0000, 0xE3A0_0000);
        arm7.step(&mut mem);
        assert_eq!(arm7.pc, 0x0000_0004);
        mem.aica_regs.arm_interrupt = true;
        arm7.fiq_masked = false;
        arm7.step(&mut mem);
        assert_eq!(arm7.pc, FIQ_VECTOR);
        assert_eq!(arm7.fiqs, 1);
    }
}
