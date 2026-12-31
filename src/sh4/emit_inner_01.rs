    use super::{emit_function, emit_insn, lookup};
    use crate::sh4::discover::{Block, End, Function};
    use crate::sh4::decode::{Insn, Op};

    #[test]
    fn rte_restores_active_register_bank_before_returning_to_interrupted_code() {
        let function = Function {
            entry: 0x8C00_0600,
            blocks: vec![Block {
                addr: 0x8C00_0600,
                insns: vec![],
                // R0 is banked; R8 is not. This slot distinguishes whether
                // the saved SR bank is active before the delay-slot executes.
                end: End::Return {
                    delay: Some(crate::sh4::decode::decode(0x6803, 0x8C00_0602)),
                    from_exception: true,
                },
            }],
        };
        let generated = emit_function(&function);
        let restore_sr = generated.find("cpu.sr = cpu.ssr;").unwrap();
        let restore_bank = generated.find("cpu.sync_bank();").unwrap();
        let delay_slot = generated.find("cpu.r[8] = cpu.r[0];").unwrap();
        let return_to_guest = generated.find("cpu.pc = cpu.spc;").unwrap();
        assert!(
            restore_sr < restore_bank && restore_bank < delay_slot && delay_slot < return_to_guest,
            "RTE must restore SR and the selected register bank before its delay slot, then resume guest code: {generated}"
        );
    }

    #[test]
    fn lookup_maps_each_basic_block_to_its_owning_function() {
        let generated = lookup(&[(0x1000, 0x1000), (0x1004, 0x1000)]);
        assert!(generated.contains("0x1004 => Some(f_00001000)"));
    }

    #[test]
    fn swapb_swaps_bytes_for_distinct_and_same_registers() {
        let mut distinct = String::new();
        let insn = crate::sh4::decode::decode(0x6318, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapB);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut distinct);
        assert!(
            distinct.contains(
                "let swapb_v = cpu.r[1]; cpu.r[3] = (swapb_v & 0xFFFF_0000) | ((swapb_v & 0x00FF) << 8) | ((swapb_v >> 8) & 0x00FF);"
            ),
            "{distinct}"
        );
        assert!(!distinct.contains("aot_fault"), "{distinct}");

        let mut same = String::new();
        let insn = crate::sh4::decode::decode(0x6338, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapB);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut same);
        assert!(
            same.contains(
                "let swapb_v = cpu.r[3]; cpu.r[3] = (swapb_v & 0xFFFF_0000) | ((swapb_v & 0x00FF) << 8) | ((swapb_v >> 8) & 0x00FF);"
            ),
            "{same}"
        );
        assert!(!same.contains("aot_fault"), "{same}");
    }

    #[test]
    fn swapw_rotates_by_16_for_distinct_and_same_registers() {
        let mut distinct = String::new();
        let insn = crate::sh4::decode::decode(0x6319, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapW);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut distinct);
        assert!(distinct.contains("cpu.r[3] = cpu.r[1].rotate_left(16);"), "{distinct}");
        assert!(!distinct.contains("aot_fault"), "{distinct}");

        let mut same = String::new();
        let insn = crate::sh4::decode::decode(0x6339, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapW);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut same);
        assert!(same.contains("cpu.r[3] = cpu.r[3].rotate_left(16);"), "{same}");
        assert!(!same.contains("aot_fault"), "{same}");
    }

    #[test]
    fn tst_sets_only_the_t_bit_from_the_register_mask() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x2638, 0x1000);
        assert_eq!(insn.op, Op::Tst);
        emit_insn(&insn, 0x1000, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\ncpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.set_t((cpu.r[6] & cpu.r[3]) == 0);\ncpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn addc_writes_low_sum_and_sets_t_only_for_unsigned_carry() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x323E, 0x8C18_212C);
        assert_eq!(insn.op, Op::Addc);
        emit_insn(&insn, 0x8C18_212C, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c18212c;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let addc_sum = cpu.r[2] as u64 + cpu.r[3] as u64 + cpu.t() as u64; cpu.r[2] = addc_sum as u32; cpu.set_t(addc_sum > 0xffff_ffff);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn cmp_str_sets_t_when_any_corresponding_byte_matches() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x232C, 0x1000);
        assert_eq!(insn.op, Op::CmpStr);
        emit_insn(&insn, 0x1000, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let cmp_str_xor = cpu.r[3] ^ cpu.r[2]; cpu.set_t((cmp_str_xor & 0xFF00_0000 == 0) | (cmp_str_xor & 0x00FF_0000 == 0) | (cmp_str_xor & 0x0000_FF00 == 0) | (cmp_str_xor & 0x0000_00FF == 0));\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mov_l_store_r0_writes_m_plus_r0_to_n() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0456, 0x8C18_15E0);
        assert_eq!(insn.op, Op::MovLStoreR0);
        emit_insn(&insn, 0x8C18_15E0, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1815e0;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write32(cpu.r[4].wrapping_add(cpu.r[0]), cpu.r[5]);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mov_w_store_r0_wraps_address_writes_only_halfword_and_preserves_flags() {
        let pc = 0x8C14_71FC;
        let insn = crate::sh4::decode::decode(0x0455, pc);
        assert_eq!(insn.op, Op::MovWStoreR0);

        let mut generated = String::new();
        emit_insn(&insn, pc, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1471fc;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write16(cpu.r[4].wrapping_add(cpu.r[0]), cpu.r[5] as u16);\n\
             cpu.mem.tick_video(1);\n"
        );

        let mut cpu = crate::dc::Cpu::new();
        cpu.r[0] = 1;
        cpu.r[4] = 0xFFFF_FFFF;
        cpu.r[5] = 0x1234_BEEF;
        cpu.mem.write32(0, 0xA1B2_C3D4);
        cpu.sr = 0x4000_00F1;
        let sr_before = cpu.sr;
        cpu.exec_insn(&insn);
        assert_eq!(cpu.mem.read32(0), 0xA1B2_BEEF);
        assert_eq!(cpu.mem.read8(2), 0xB2);
        assert_eq!(cpu.mem.read8(3), 0xA1);
        assert_eq!(cpu.sr, sr_before);
    }

    #[test]
    fn mov_l_load_r0_reads_m_plus_r0_into_n() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x004E, 0x8C1A_837A);
        assert_eq!(insn.op, Op::MovLLoadR0);
        emit_insn(&insn, 0x8C1A_837A, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a837a;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.r[0] = cpu.mem.read32(cpu.r[4].wrapping_add(cpu.r[0]));\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mov_b_load_r0_sign_extends_indexed_byte_into_n() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x014C, 0x8C1A_9348);
        assert_eq!(insn.op, Op::MovBLoadR0);
        emit_insn(&insn, 0x8C1A_9348, true, &mut generated);
        assert_eq!(
            generated,
            concat!(
                "cpu.mem.pc = 0x8c1a9348;\n",
                "cpu.steps = cpu.steps.wrapping_add(1);\n",
                "cpu.r[1] = cpu.mem.read8(cpu.r[4].wrapping_add(cpu.r[0])) as i8 as i32 as u32;\n",
                "cpu.mem.tick_video(1);\n"
            )
        );
    }

    #[test]
    fn fldi0_writes_zero_to_selected_fr_bank_without_touching_other_bank() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF48D, 0x8C14_A100);
        assert_eq!(insn.op, Op::Fldi0);
        emit_insn(&insn, 0x8C14_A100, true, &mut generated);
        assert_eq!(
            generated,
            concat!(
                "cpu.mem.pc = 0x8c14a100;\n",
                "cpu.steps = cpu.steps.wrapping_add(1);\n",
                "if cpu.fpscr & 0x200000 != 0 { cpu.xf[4] = 0; } else { cpu.fr[4] = 0; }\n",
                "cpu.mem.tick_video(1);\n"
            )
        );
    }

    #[test]
    fn fldi1_emits_single_precision_one_to_selected_fr_bank() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF49D, 0x8C14_A526);
        assert_eq!(insn.op, Op::Fldi1);
        emit_insn(&insn, 0x8C14_A526, true, &mut generated);
        assert!(generated.contains(
            "if cpu.fpscr & 0x200000 != 0 { cpu.xf[4] = 0x3f800000; } else { cpu.fr[4] = 0x3f800000; }"
        ));
    }

    #[test]
    fn fadd_emits_shared_active_bank_and_precision_semantics() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF440, 0x8C14_A528);
        assert_eq!(insn.op, Op::Fadd);
        emit_insn(&insn, 0x8C14_A528, true, &mut generated);
        assert!(generated.contains("aot_fadd(cpu, 4, 4);"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn fmul_emits_shared_active_bank_and_precision_semantics() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF342, 0x8C18_2932);
        assert_eq!(insn.op, Op::Fmul);
        emit_insn(&insn, 0x8C18_2932, true, &mut generated);
        assert!(generated.contains("aot_fmul(cpu, 3, 4);"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn ftrc_emits_shared_interpreter_semantics() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF33D, 0x8C18_2934);
        assert_eq!(insn.op, Op::Ftrc);
        emit_insn(&insn, 0x8C18_2934, true, &mut generated);
        assert!(generated.contains("aot_ftrc(cpu, 3);"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn sts_fpul_emits_register_transfer_without_native_fault() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x035A, 0x8C18_293C);
        assert_eq!(insn.op, Op::StsFpul);
        emit_insn(&insn, 0x8C18_293C, true, &mut generated);
        assert!(generated.contains("cpu.r[3] = cpu.fpul;"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn fmov_aot_emission_uses_shared_sz_aware_helpers() {
        for (raw, expected) in [
            (0xFDF9, "aot_fmov_load_inc(cpu, 13, 15);"),
            (0xF343, "aot_fdiv(cpu, 3, 4);"),
            (0xF44D, "aot_fneg(cpu, 4);"),
            (0xF447, "aot_fmov_store_r0(cpu, 4, 4);"),
            (0xF45B, "aot_fmov_store_dec(cpu, 4, 5);"),
            (0xF34A, "aot_fmov_store_rn(cpu, 3, 4);"),
            (0xF448, "aot_fmov_load_rn(cpu, 4, 4);"),
            (0xF346, "aot_fmov_load_r0(cpu, 3, 4);"),
        ] {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x1000);
            emit_insn(&insn, 0x1000, true, &mut generated);
            assert!(generated.contains(expected), "{generated}");
        }
    }

    #[test]
    fn shld_uses_signed_shift_count_for_logical_left_or_right() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x473D, 0x8C18_172E);
        assert_eq!(insn.op, Op::Shld);
        emit_insn(&insn, 0x8C18_172E, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c18172e;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let shld_shift = cpu.r[3] as i32; let shld_amt = cpu.r[3] & 0x1f; cpu.r[7] = if shld_shift >= 0 { cpu.r[7] << shld_amt } else if shld_amt == 0 { 0 } else { cpu.r[7] >> (32 - shld_amt) };\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.set_t"), "SHLD does not change T: {generated}");
    }

    #[test]
    fn shad_uses_signed_right_shift_and_preserves_t() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x412C, 0x8C1A_9A04);
        assert_eq!(insn.op, Op::Shad);
        emit_insn(&insn, 0x8C1A_9A04, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a9a04;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let shad_shift = cpu.r[2] as i32; let shad_amt = cpu.r[2] & 0x1f; cpu.r[1] = if shad_shift >= 0 { cpu.r[1] << shad_amt } else if shad_amt == 0 { if (cpu.r[1] as i32) < 0 { 0xffff_ffff } else { 0 } } else { ((cpu.r[1] as i32) >> (32 - shad_amt)) as u32 };\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.set_t"), "SHAD does not change T: {generated}");
    }

    #[test]
    fn div0s_sets_q_m_and_t_from_operand_signs() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x2127, 0x8C0C_AB9E);
        assert_eq!(insn.op, Op::Div0s);
        emit_insn(&insn, 0x8C0C_AB9E, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0cab9e;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let div0s_q = cpu.r[1] & 0x80000000 != 0; let div0s_m = cpu.r[2] & 0x80000000 != 0; cpu.set_q(div0s_q); cpu.set_m(div0s_m); cpu.set_t(div0s_q != div0s_m);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn div0u_clears_q_m_and_t_without_faulting() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0019, 0x8C0C_ADC4);
        assert_eq!(insn.op, Op::Div0u);
        emit_insn(&insn, 0x8C0C_ADC4, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0cadc4;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.set_m(false); cpu.set_q(false); cpu.set_t(false);\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.aot_fault"));
    }

    #[test]
    fn lds_fpul_register_form_is_emitted_without_fault() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x435A, 0x8C14_A852);
        assert_eq!(insn.op, Op::LdsFpul);
        emit_insn(&insn, 0x8C14_A852, true, &mut generated);
        assert!(generated.contains("cpu.fpul = cpu.r[3];"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn ocbi_is_a_noop_without_fault() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0493, 0x8C16_A154);
        assert_eq!(insn.op, Op::Ocbi);
        emit_insn(&insn, 0x8C16_A154, true, &mut generated);
        assert!(generated.contains("cpu.mem.pc = 0x8c16a154;"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn subc_writes_low_difference_and_sets_t_for_unsigned_borrow() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x333A, 0x8C0C_ABA0);
        assert_eq!(insn.op, Op::Subc);
        emit_insn(&insn, 0x8C0C_ABA0, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0caba0;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let subc_diff = (cpu.r[3] as u64).wrapping_sub(cpu.r[3] as u64 + cpu.t() as u64); cpu.r[3] = subc_diff as u32; cpu.set_t(subc_diff > 0xffff_ffff);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mulu_writes_unsigned_16x16_product_to_macl() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x220E, 0x8C16_BD0E);
        assert_eq!(insn.op, Op::MuluW);
        emit_insn(&insn, 0x8C16_BD0E, true, &mut generated);
        assert!(
            generated.contains(
                "cpu.macl = (cpu.r[2] as u16 as u32).wrapping_mul(cpu.r[0] as u16 as u32);"
            ),
            "{generated}"
        );
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn rotr_rotates_right_and_sets_t_from_lsb() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4005, 0x8C1A_8B08);
        assert_eq!(insn.op, Op::Rotr);
        emit_insn(&insn, 0x8C1A_8B08, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a8b08;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let rot_v = cpu.r[0]; cpu.set_t(rot_v & 1 != 0); cpu.r[0] = rot_v.rotate_right(1);\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn rotcr_rotates_t_into_msb_and_lsb_into_t() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4225, 0x8C0C_AD8C);
        assert_eq!(insn.op, Op::Rotcr);
        emit_insn(&insn, 0x8C0C_AD8C, true, &mut generated);
        assert!(generated.contains("rotcr_carry"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn rotcl_shifts_old_t_into_register_and_old_msb_into_t() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4124, 0x8C0C_ABA6);
        assert_eq!(insn.op, Op::Rotcl);
        emit_insn(&insn, 0x8C0C_ABA6, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0caba6;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let rotcl_carry = cpu.r[1] & 0x80000000 != 0; cpu.r[1] = (cpu.r[1] << 1) | cpu.t() as u32; cpu.set_t(rotcl_carry);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn div1_delegates_to_cpu_q_m_t_transition_helper() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x3304, 0x8C0C_ABA8);
        assert_eq!(insn.op, Op::Div1);
        emit_insn(&insn, 0x8C0C_ABA8, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0caba8;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.div1(0, 3);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mul_l_writes_low_unsigned_product_to_macl() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0237, 0x8C1A_8FC4);
        assert_eq!(insn.op, Op::MulL);
        emit_insn(&insn, 0x8C1A_8FC4, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a8fc4;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.macl = cpu.r[2].wrapping_mul(cpu.r[3]);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn sts_macl_in_bsr_delay_slot_keeps_pr_and_single_cycle_accounting() {
        let call_pc = 0x8C1A_8FC6;
        let delay_pc = 0x8C1A_8FC8;
        let return_pc = 0x8C1A_8FCA;
        let target = 0x8C1A_85C0;
        let delay = crate::sh4::decode::decode(0x041A, delay_pc);
        assert_eq!(delay.op, Op::StsMacl);

        let function = Function {
            entry: call_pc,
            blocks: vec![Block {
                addr: call_pc,
                insns: vec![],
                end: End::Call { target, ret: return_pc, delay: Some(delay) },
            }],
        };
        let generated = emit_function(&function);
        let pr = generated.find("cpu.pr = 0x8c1a8fca;").unwrap();
        let slot = generated.find("cpu.mem.pc = 0x8c1a8fc8;").unwrap();
        assert!(generated.contains("cpu.r[4] = cpu.macl;"), "unsupported delay slot: {generated}");
        let write = generated.find("cpu.r[4] = cpu.macl;").unwrap();
        let tick = generated.find("cpu.mem.tick_video(1);").unwrap();
        let jump = generated.find("cpu.pc = 0x8c1a85c0;").unwrap();
        assert!(pr < slot && slot < write && write < tick && tick < jump, "{generated}");
        assert_eq!(generated.matches("cpu.steps = cpu.steps.wrapping_add(1);").count(), 1);
        assert_eq!(generated.matches("cpu.mem.tick_video(1);").count(), 1);
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn mov_b_load_inc_sign_extends_and_only_increments_distinct_source() {
        for (opcode, expected) in [
            (0x6274, "cpu.r[2] = cpu.mem.read8(cpu.r[7]) as i8 as i32 as u32; cpu.r[7] = cpu.r[7].wrapping_add(1);"),
            (0x6224, "cpu.r[2] = cpu.mem.read8(cpu.r[2]) as i8 as i32 as u32;"),
        ] {
            let mut generated = String::new();
            emit_insn(&crate::sh4::decode::decode(opcode, 0x1000), 0x1000, false, &mut generated);
            assert_eq!(generated, format!("cpu.mem.pc = 0x1000;\n{expected}\n"));
        }
    }

