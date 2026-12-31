impl Cpu {
    /// DIV1: un passo della divisione a 32 bit (semantica dalla specifica SLEIGH).
    pub fn div1(&mut self, m: usize, n: usize) {
        let tmp2 = self.r[m];
        let mut rn = self.r[n];
        let old_q = self.q();
        let m_flag = self.m();
        self.set_q(rn & 0x8000_0000 != 0);
        rn = (rn << 1) | self.t() as u32;
        let tmp0 = rn;
        let tmp1: bool;
        if !old_q && !m_flag {
            rn = rn.wrapping_sub(tmp2);
            tmp1 = rn > tmp0;
            let q = self.q();
            self.set_q(if q { !tmp1 } else { tmp1 });
        } else if !old_q && m_flag {
            rn = rn.wrapping_add(tmp2);
            tmp1 = rn < tmp0;
            let q = self.q();
            self.set_q(if q { tmp1 } else { !tmp1 });
        } else if old_q && !m_flag {
            rn = rn.wrapping_add(tmp2);
            tmp1 = rn < tmp0;
            let q = self.q();
            self.set_q(if q { !tmp1 } else { tmp1 });
        } else {
            rn = rn.wrapping_sub(tmp2);
            tmp1 = rn > tmp0;
            let q = self.q();
            self.set_q(if q { tmp1 } else { !tmp1 });
        }
        let q = self.q();
        self.set_t(q == m_flag);
        self.r[n] = rn;
    }

    /// Le istruzioni in virgola mobile stanno in fpu.rs
    pub fn exec_fpu(&mut self, insn: &Insn) -> Flow {
        super::fpu::exec(self, insn)
    }

    /// Esegue una singola istruzione (usata dal codice tradotto per le
    /// istruzioni non ancora tradotte in linea).
    pub fn exec_insn(&mut self, insn: &Insn) -> Flow {
        self.exec(insn)
    }

    /// Calls only compiled AOT code; it never falls through to the interpreter.
    /// On failure, `aot_fault` and `pc` identify the first untranslated guest PC.
    pub fn call_target_aot(&mut self, target: u32, ret: u32) -> bool {
        if self.aot_fault.is_some() {
            return false;
        }
        // Yield to the existing host BIOS dispatcher at its trap range. This
        // is a runtime service, not guest instruction interpretation.
        if (super::bios::TRAP_BASE..super::bios::TRAP_BASE + 20).contains(&target) {
            self.pc = target;
            return false;
        }
        let (function, entry) = match self.aot_block(target) {
            Some(block) => block,
            None => {
                self.pc = target;
                self.aot_fault = Some(target);
                return false;
            }
        };
        self.pc = entry;
        self.mem.pc = entry;
        function(self);
        if self.aot_fault.is_some() {
            return false;
        }
        if self.pc != ret {
            let missing_pc = self.pc;
            self.aot_fault = Some(missing_pc);
            return false;
        }
        true
    }

    /// Diagnostic-only interpreter helper: uses translated code where present,
    /// then interprets until returning to `ret`.
    pub fn call_target(&mut self, target: u32, ret: u32) {
        let saved = self.pc;
        match lookup_aot(target) {
            Some(f) => f(self),
            None => self.pc = target,
        }
        if self.pc != ret {
            for _ in 0..50_000_000 {
                if self.pc == ret {
                    break;
                }
                self.step();
            }
        }
        self.pc = saved;
    }
}
/// Per BSR/JSR/BSRF il registro PR prende l'indirizzo dopo l'istruzione di ritardo.
fn insn_pc_plus_4(_insn: &Insn, pc_after: u32) -> u32 {
    // `pc_after` è già l'indirizzo dell'istruzione di ritardo + 2
    pc_after.wrapping_add(2)
}

#[cfg(test)]
mod interrupt_tests {
    use super::*;

    #[test]
    fn p2_code_alias_normalizes_to_p1_but_non_p2_addresses_do_not() {
        assert_eq!(p2_alias_to_p1(0xAC16_A090), Some(0x8C16_A090));
        assert_eq!(p2_alias_to_p1(0x8C16_A090), None);
        assert_eq!(p2_alias_to_p1(0x0C16_A090), None);
    }

    #[test]
    fn interrupt_obeys_bl_and_imask_and_enters_architectural_vector() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x8C012340;
        cpu.r[15] = 0x8C00F400;
        cpu.vbr = 0x8C000000;
        cpu.sr = 0x00000020; // IMASK=2 permits level 6.
        assert!(cpu.enter_interrupt(6));
        assert_eq!(cpu.intevt(), 0x320);
        assert_eq!(cpu.mem.read32(0xFF00_0028), 0x320);
        assert_eq!(cpu.pc, 0x8C000600);
        assert_eq!(cpu.spc, 0x8C012340);
        assert_eq!(cpu.ssr, 0x20);
        assert_eq!(cpu.sgr, 0x8C00F400);
        assert_ne!(cpu.sr & 0x10000000, 0);

        // Reproduce the guest's MOV.L @R1,R1 at the reported handler PC.
        // SH-4 encoding: 0110 nnnn mmmm 0010, with n=m=1 => 0x6112.
        cpu.pc = 0x8C000636;
        cpu.r[1] = CCN_INTEVT_ADDRESS;
        cpu.mem.write16(cpu.pc, 0x6112);
        cpu.step();
        assert_eq!(cpu.r[1], 0x320);
        assert_eq!(cpu.pc, 0x8C000638);
    }

    #[test]
    fn interrupt_is_not_delivered_when_bl_or_imask_blocks_it() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x1234;
        cpu.sr = 0x10000000;
        assert!(!cpu.enter_interrupt(6));
        assert_eq!(cpu.pc, 0x1234);
        assert_eq!(cpu.intevt(), 0);
        cpu.sr = 0x60; // IMASK=6 blocks level 6.
        assert!(!cpu.enter_interrupt(6));
        assert_eq!(cpu.pc, 0x1234);
        assert_eq!(cpu.intevt(), 0);
    }

    #[test]
    fn rte_restores_sr_and_spc_but_does_not_invent_sgr_stack_restore() {
        let mut cpu = Cpu::new();
        cpu.sr = 0x20;
        cpu.pc = 0x8C001000;
        cpu.r[15] = 0x8C00F400;
        assert!(cpu.enter_interrupt(6));
        cpu.r[15] = 0x8C00E000; // handler chose to use a different stack value.
        let insn = decode(0x002B, cpu.pc); // RTE
        let Flow::Branch(target) = cpu.exec(&insn) else { panic!("RTE must branch to SPC"); };
        cpu.pc = target;
        cpu.sync_bank();
        assert_eq!(cpu.sr, 0x20);
        assert_eq!(cpu.pc, 0x8C001000);
        assert_eq!(cpu.r[15], 0x8C00E000);
    }

    #[test]
    fn missing_aot_call_target_fails_without_interpreter_steps() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x8C010000;
        let before = cpu.steps;
        let target = 0xDEAD_BEEF;

        assert!(!cpu.call_target_aot(target, 0x8C010004));
        assert_eq!(cpu.steps, before);
        assert_eq!(cpu.pc, target);
        assert_eq!(cpu.aot_fault, Some(target));
    }

    #[test]
    fn sts_fpul_copies_system_register_to_encoded_gpr() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x8C18_293C;
        cpu.fpul = 0x0000_00FF;
        cpu.r[3] = 0xDEAD_BEEF;
        cpu.mem.write16(cpu.pc, 0x035A); // STS FPUL,R3
        cpu.step();
        assert_eq!(cpu.r[3], 0x0000_00FF);
        assert_eq!(cpu.pc, 0x8C18_293E);
    }
}

#[cfg(test)]
mod div1_tests {
    use super::Cpu;

    #[test]
    fn div1_covers_q_m_t_transition_matrix_and_preserves_other_sr_bits() {
        let cases = [
            // old Q, M, T, Rn, Rm, expected Rn, Q, T
            (false, false, false, 0x0000_0000, 0x0000_0020, 0xFFFF_FFE0, true, false),
            (false, false, true, 0x0000_0001, 0x0000_0001, 0x0000_0002, false, true),
            (false, true, false, 0x7FFF_FFFF, 0x0000_0002, 0x0000_0000, false, false),
            (false, true, true, 0x0000_0001, 0x0000_0001, 0x0000_0004, true, true),
            (true, false, false, 0x7FFF_FFFF, 0x0000_0002, 0x0000_0000, true, false),
            (true, false, true, 0x0000_0001, 0x0000_0001, 0x0000_0004, false, true),
            (true, true, false, 0x8000_0000, 0x0000_0000, 0x0000_0000, false, false),
            (true, true, true, 0x8000_0000, 0x0000_0002, 0xFFFF_FFFF, true, true),
        ];

        for (old_q, m_flag, old_t, rn, rm, expected_rn, expected_q, expected_t) in cases {
            let mut cpu = Cpu::new();
            let preserved_sr = 0x4000_0020;
            cpu.sr = preserved_sr
                | (u32::from(old_q) << 8)
                | (u32::from(m_flag) << 9)
                | u32::from(old_t);
            cpu.r[3] = rn;
            cpu.r[0] = rm;

            cpu.div1(0, 3);

            assert_eq!(cpu.r[3], expected_rn, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.q(), expected_q, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.m(), m_flag, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.t(), expected_t, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.sr & !0x301, preserved_sr, "unrelated SR bits changed");
        }
    }
}

#[cfg(test)]
mod tas_tests {
    use super::Cpu;

    #[test]
    fn tas_sets_t_only_for_zero_byte_and_preserves_other_bits() {
        let mut cpu = Cpu::new();
        cpu.r[1] = 0x8C00_1000;

        cpu.mem.write8(0x8C00_1000, 0x01);
        cpu.aot_tas(1);
        assert!(!cpu.t());
        assert_eq!(cpu.mem.read8(0x8C00_1000), 0x81);

        cpu.mem.write8(0x8C00_1000, 0x00);
        cpu.aot_tas(1);
        assert!(cpu.t());
        assert_eq!(cpu.mem.read8(0x8C00_1000), 0x80);

        cpu.mem.write8(0x8C00_1000, 0x7F);
        cpu.aot_tas(1);
        assert!(!cpu.t());
        assert_eq!(cpu.mem.read8(0x8C00_1000), 0xFF);
    }
}

#[cfg(test)]
mod shift_tests {
    use super::Cpu;
    use crate::sh4::decode::decode;

    fn exec_raw(cpu: &mut Cpu, raw: u16) {
        let insn = decode(raw, cpu.pc);
        let _ = cpu.exec(&insn);
    }

    #[test]
    fn shift_and_rotate_by_one_update_t_flag() {
        let mut cpu = Cpu::new();

        // SHLL R0 (0x4000): MSB -> T
        cpu.r[0] = 0x8000_0001;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4000);
        assert_eq!(cpu.r[0], 0x0000_0002);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4000);
        assert_eq!(cpu.r[0], 0x0000_0004);
        assert!(!cpu.t());

        // SHLR R0 (0x4001): LSB -> T
        cpu.r[0] = 0x8000_0003;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4001);
        assert_eq!(cpu.r[0], 0x4000_0001);
        assert!(cpu.t());
        cpu.r[0] = 0x0000_0002;
        exec_raw(&mut cpu, 0x4001);
        assert_eq!(cpu.r[0], 0x0000_0001);
        assert!(!cpu.t());

        // SHAL R0 (0x4020): MSB -> T
        cpu.r[0] = 0x8000_0005;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4020);
        assert_eq!(cpu.r[0], 0x0000_000A);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4020);
        assert_eq!(cpu.r[0], 0x0000_0014);
        assert!(!cpu.t());

        // SHAR R0 (0x4021): LSB -> T, sign-extends
        cpu.r[0] = 0x8000_0003;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4021);
        assert_eq!(cpu.r[0], 0xC000_0001);
        assert!(cpu.t());
        cpu.r[0] = 0x8000_0002;
        exec_raw(&mut cpu, 0x4021);
        assert_eq!(cpu.r[0], 0xC000_0001);
        assert!(!cpu.t());

        // ROTL R0 (0x4004): MSB -> T & LSB
        cpu.r[0] = 0x8000_0000;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4004);
        assert_eq!(cpu.r[0], 0x0000_0001);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4004);
        assert_eq!(cpu.r[0], 0x0000_0002);
        assert!(!cpu.t());

        // ROTR R0 (0x4005): LSB -> T & MSB
        cpu.r[0] = 0x0000_0001;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4005);
        assert_eq!(cpu.r[0], 0x8000_0000);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4005);
        assert_eq!(cpu.r[0], 0x4000_0000);
        assert!(!cpu.t());
    }

    #[test]
    fn shad_and_shld_handle_positive_negative_and_minus_32() {
        let mut cpu = Cpu::new();

        // SHAD R0, R1 (0x401C)
        cpu.r[0] = 0x0000_0003;
        cpu.r[1] = 4;
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0x0000_0030);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-1i32) as u32;
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0xC000_0000);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-31i32) as u32;
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        cpu.r[0] = 0x8000_0001;
        cpu.r[1] = 0xFFFF_FFE0; // -32
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        cpu.r[0] = 0x7FFF_FFFF;
        cpu.r[1] = 0xFFFF_FFE0; // -32
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0);

        // SHLD R0, R1 (0x401D)
        cpu.r[0] = 0x0000_0003;
        cpu.r[1] = 4;
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0x0000_0030);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-1i32) as u32;
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0x4000_0000);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-31i32) as u32;
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0x0000_0001);

        cpu.r[0] = 0x8000_0001;
        cpu.r[1] = 0xFFFF_FFE0; // -32
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0);
    }

    #[test]
    fn signed_modulo_fixup_sequence_preserves_even_remainders() {
        // Reproduces SH-4 __smodsi3 tail at 0x8c0cad90:
        // div0s r0, r3; shar r3; div1 r0, r3
        // Before 0x8c0cad90, r3 holds the unadjusted negative remainder (rem - divisor).
        let divisor = 0x0007_1000u32;
        for rem in [0x0007_0800u32, 0x0000_0000u32, 0x0007_0801u32] {
            let mut cpu = Cpu::new();
            cpu.r[0] = divisor;
            cpu.r[3] = rem.wrapping_sub(divisor);
            cpu.set_t((rem & 1) == 0); // stale opposite T must be overwritten by SHAR
            exec_raw(&mut cpu, 0x2307); // DIV0S R0, R3
            exec_raw(&mut cpu, 0x4321); // SHAR R3
            exec_raw(&mut cpu, 0x3304); // DIV1 R0, R3
            assert_eq!(cpu.r[3], rem);
        }
    }

    #[test]
    fn swap_b_preserves_upper_half_and_bswap32_idiom_matches_sh4() {
        let mut cpu = Cpu::new();
        cpu.r[1] = 0x1234_5678;
        // SWAP.B R1, R2 (0x6218): only lower 16 bits swap bytes; upper 16 bits unchanged.
        exec_raw(&mut cpu, 0x6218);
        assert_eq!(cpu.r[2], 0x1234_7856);

        // Classic SH-4 32-bit byte-swap idiom (used by CRI Sofdec MPEG bitstream reader):
        // SWAP.B R12, R12; SWAP.W R12, R12; SWAP.B R12, R12
        cpu.r[12] = 0x1234_5678;
        exec_raw(&mut cpu, 0x6CC8); // SWAP.B R12, R12 -> 0x1234_7856
        assert_eq!(cpu.r[12], 0x1234_7856);
        exec_raw(&mut cpu, 0x6CC9); // SWAP.W R12, R12 -> 0x7856_1234
        assert_eq!(cpu.r[12], 0x7856_1234);
        exec_raw(&mut cpu, 0x6CC8); // SWAP.B R12, R12 -> 0x7856_3412
        assert_eq!(cpu.r[12], 0x7856_3412);
    }

    #[test]
    fn interpreter_pc_histogram_stays_bounded() {
        let mut cpu = Cpu::new();
        for addr in 0..4096u32 {
            cpu.pc_hist.insert(0x8C01_0000 + addr * 2, 1);
        }
        cpu.pc = 0x8C02_0000;
        cpu.mem.write16(cpu.pc, 0x0009); // nop
        cpu.steps = 63;
        cpu.step();
        assert_eq!(cpu.pc_hist.len(), 4096);
    }
}
