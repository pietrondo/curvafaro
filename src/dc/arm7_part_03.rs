impl Arm7 {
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
