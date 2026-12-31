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

}
