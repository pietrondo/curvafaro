    #[test]
    fn mov_b_store_r0_emits_wrapping_byte_address_and_matches_cpu_memory_effect() {
        let pc = 0x8C19_5D58;
        let insn = crate::sh4::decode::decode(0x0E44, pc);
        assert_eq!(insn.op, Op::MovBStoreR0);

        let mut generated = String::new();
        emit_insn(&insn, pc, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c195d58;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write8(cpu.r[14].wrapping_add(cpu.r[0]), cpu.r[4] as u8);\n\
             cpu.mem.tick_video(1);\n"
        );

        let mut cpu = crate::dc::Cpu::new();
        cpu.r[14] = 0xFFFF_FFF0;
        cpu.r[0] = 0x40;
        cpu.r[4] = 0x1234_56AB;
        cpu.mem.write32(0x30, 0xA1B2_C3D4);
        let sr_before = cpu.sr;
        cpu.exec_insn(&insn);
        assert_eq!(cpu.mem.read8(0x30), 0xAB);
        assert_eq!(cpu.mem.read8(0x31), 0xC3);
        assert_eq!(cpu.sr, sr_before);
    }

    #[test]
    fn mov_b_store_disp_r0_wraps_address_and_preserves_adjacent_bytes_and_flags() {
        let pc = 0x8C0C_B054;
        let insn = crate::sh4::decode::decode(0x8011, pc);
        assert_eq!(insn.op, Op::MovBStoreDispR0);

        let mut generated = String::new();
        emit_insn(&insn, pc, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0cb054;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write8(cpu.r[1].wrapping_add(0x1u32), cpu.r[0] as u8);\n\
             cpu.mem.tick_video(1);\n"
        );

        let mut cpu = crate::dc::Cpu::new();
        cpu.r[0] = 0x1234_56AB;
        cpu.r[1] = 0xFFFF_FFFF;
        cpu.mem.write32(0, 0xA1B2_C3D4);
        cpu.sr = 0x4000_00F1;
        let sr_before = cpu.sr;
        cpu.exec_insn(&insn);
        assert_eq!(cpu.mem.read8(0), 0xAB);
        assert_eq!(cpu.mem.read8(1), 0xC3);
        assert_eq!(cpu.mem.read8(2), 0xB2);
        assert_eq!(cpu.sr, sr_before);
    }

    #[test]
    fn mov_b_load_disp_r0_sign_extends_from_base_plus_byte_displacement() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x844C, 0x8C14_877C);
        assert_eq!(insn.op, Op::MovBLoadDispR0);
        emit_insn(&insn, 0x8C14_877C, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c14877c;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.r[0] = cpu.mem.read8(cpu.r[4].wrapping_add(0xcu32)) as i8 as i32 as u32;\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn stc_sr_copies_status_to_the_encoded_register() {
        let mut generated = String::new();
        emit_insn(&crate::sh4::decode::decode(0x0502, 0x1000), 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[5] = cpu.sr;\n");
    }

    #[test]
    fn ldc_sr_requires_privilege_masks_status_and_syncs_register_bank() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x400E, 0x1000);
        assert_eq!(insn.op, Op::LdcSr);
        emit_insn(&insn, 0x1000, false, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\n\
             if cpu.sr & 0x40000000 == 0 { cpu.aot_fault = Some(0x1000); cpu.pc = 0x1000; return; } \
             cpu.sr = cpu.r[0] & 0x700083f3; cpu.sync_bank();\n"
        );
    }

    #[test]
    fn stc_vbr_copies_vector_base_to_encoded_register() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0E22, 0x1000);
        assert_eq!(insn.op, Op::StcVbr);
        emit_insn(&insn, 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[14] = cpu.vbr;\n");
    }

    #[test]
    fn ocbp_emits_a_timed_noop() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x04A3, 0x1000);
        assert_eq!(insn.op, Op::Ocbp);
        emit_insn(&insn, 0x1000, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             \n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn dt_decrements_register_sets_t_on_zero_and_accounts_instruction() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4510, 0x8C16_AEF6);
        assert_eq!(insn.op, Op::Dt);
        emit_insn(&insn, 0x8C16_AEF6, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c16aef6;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.r[5] = cpu.r[5].wrapping_sub(1); cpu.set_t(cpu.r[5] == 0);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn shar_sign_extends_before_shift_and_sets_t_from_lsb() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4221, 0x8C16_AFF0);
        assert_eq!(insn.op, Op::Shar);
        emit_insn(&insn, 0x8C16_AFF0, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c16aff0;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let shift_v = cpu.r[2]; cpu.set_t(shift_v & 1 != 0); cpu.r[2] = ((shift_v as i32) >> 1) as u32;\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn unsupported_delay_slot_fault_reports_its_own_pc() {
        let function = Function {
            entry: 0x8C16_AEA4,
            blocks: vec![Block {
                addr: 0x8C16_AEA4,
                insns: vec![],
                end: End::Branch {
                    target: 0x8C16_AEA8,
                    cond: None,
                    fallthrough: 0x8C16_AEA8,
                    delay: Some(Insn {
                        op: Op::Unknown,
                        n: 0,
                        m: 0,
                        d: 0,
                        raw: 0xFFFF,
                    }),
                },
            }],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("cpu.aot_fault = Some(0x8c16aea6)"));
        assert!(generated.contains("cpu.mem.pc = 0x8c16aea6;"));
    }

    #[test]
    fn and_imm_masks_r0_with_unsigned_immediate() {
        let mut generated = String::new();
        emit_insn(&crate::sh4::decode::decode(0xc9f0, 0x1000), 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[0] &= 0xf0u32;\n");
    }

    #[test]
    fn or_imm_sets_r0_bits_with_unsigned_immediate() {
        let mut generated = String::new();
        emit_insn(&crate::sh4::decode::decode(0xcbf0, 0x1000), 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[0] |= 0xf0u32;\n");
    }

    #[test]
    fn mov_w_load_r0_sign_extends_indexed_halfword() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x001d, 0x8c18_651e);
        assert_eq!(insn.op, Op::MovWLoadR0);
        emit_insn(&insn, 0x8c18_651e, false, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c18651e;\ncpu.r[0] = cpu.mem.read16(cpu.r[1].wrapping_add(cpu.r[0])) as i16 as i32 as u32;\n"
        );
    }

    #[test]
    fn braf_uses_pc_plus_four_plus_register_and_preserves_pr() {
        let function = Function {
            entry: 0x8c18_6520,
            blocks: vec![Block {
                addr: 0x8c18_6520,
                insns: vec![],
                end: End::Braf {
                    reg: 0,
                    base: 0x8c18_6524,
                    delay: Some(Insn { op: Op::Nop, n: 0, m: 0, d: 0, raw: 0x0009 }),
                },
            }],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("let jump_target = 0x8c186524u32.wrapping_add(cpu.r[0]);"));
        assert!(generated.contains("cpu.pc = jump_target;"));
        assert!(generated.contains("cpu.mem.pc = 0x8c186522;"));
        assert!(!generated.contains("cpu.pr ="));
    }

    #[test]
    fn system_and_control_register_transfers_emit_direct_assignments() {
        let cases = [
            (0x032a_u16, "cpu.r[3] = cpu.pr;"),
            (0x040a_u16, "cpu.r[4] = cpu.mach;"),
            (0x0512_u16, "cpu.r[5] = cpu.gbr;"),
            (0x462a_u16, "cpu.pr = cpu.r[6];"),
            (0x470a_u16, "cpu.mach = cpu.r[7];"),
            (0x481a_u16, "cpu.macl = cpu.r[8];"),
            (0x491e_u16, "cpu.gbr = cpu.r[9];"),
            (0x4a2e_u16, "cpu.vbr = cpu.r[10];"),
        ];
        for (raw, expected) in cases {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x8c0d_6d28);
            emit_insn(&insn, 0x8c0d_6d28, false, &mut generated);
            assert!(
                generated.contains(expected),
                "raw 0x{raw:04x} ({:?}) emitted:\n{generated}",
                insn.op
            );
            assert!(
                !generated.contains("aot_fault"),
                "raw 0x{raw:04x} unexpectedly emitted aot_fault"
            );
        }
    }

    #[test]
    fn supports_op_matches_emitted_and_control_instructions() {
        assert!(super::supports_op(Op::MovReg, false));
        assert!(super::supports_op(Op::Bra, false));
        assert!(super::supports_op(Op::LdcSr, false));
        assert!(super::supports_op(Op::FcmpEq, false));
        assert!(super::supports_op(Op::LdcSsr, false));
        assert!(super::supports_op(Op::LdcSpc, false));
        assert!(super::supports_op(Op::StcLBank, false));
        assert!(super::supports_op(Op::LdcLBank, false));
        assert!(super::supports_op(Op::StcLSr, false));
        assert!(!super::supports_op(Op::Bsrf, false));
        assert!(!super::supports_op(Op::Unknown, false));
    }

    #[test]
    fn context_switch_and_fcmp_eq_opcodes_emit_without_aot_fault() {
        let cases = [
            (0xf534_u16, "dc::fpu::aot_fcmp_eq(cpu, 5, 3);"),
            (0x403e_u16, "cpu.ssr = cpu.r[0];"),
            (0x404e_u16, "cpu.spc = cpu.r[0];"),
            (0x4ff3_u16, "cpu.mem.write32(a, cpu.bank[7]);"),
            (0x4f87_u16, "cpu.bank[0] = cpu.mem.read32(a);"),
            (0x4f03_u16, "cpu.mem.write32(a, cpu.sr);"),
            (0x4f56_u16, "cpu.fpul = cpu.mem.read32(a);"),
        ];
        for (raw, expected) in cases {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x8c17_1f00);
            emit_insn(&insn, 0x8c17_1f00, false, &mut generated);
            assert!(
                generated.contains(expected),
                "raw 0x{raw:04x} ({:?}) emitted:\n{generated}",
                insn.op
            );
            assert!(
                !generated.contains("aot_fault"),
                "raw 0x{raw:04x} ({:?}) unexpectedly emitted aot_fault:\n{generated}",
                insn.op
            );
        }
    }

    #[test]
    fn unsupported_instruction_fails_closed_without_interpreter_fallback() {
        let function = Function {
            entry: 0x1000,
            blocks: vec![Block {
                addr: 0x1000,
                insns: vec![Insn { op: Op::Unknown, n: 0, m: 0, d: 0, raw: 0xffff }],
                end: End::Fallback { addr: 0x1000 },
            }],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("cpu.aot_fault = Some(0x1000)"));
        assert!(!generated.contains("cpu.exec_insn"));
    }

    #[test]
    fn entries_table_emits_const_slice_of_block_to_function_pointers() {
        let generated = super::entries_table(&[(0x8c01_0000, 0x8c01_0000), (0x8c01_0010, 0x8c01_0000)]);
        assert!(generated.contains("pub const ENTRIES: &[(u32, fn(&mut Cpu))] = &["));
        assert!(generated.contains("(0x8c010000, f_8c010000),"));
        assert!(generated.contains("(0x8c010010, f_8c010000),"));
    }

    #[test]
    fn emit_block_coalesces_step_and_video_tick_accounting_to_once_per_block() {
        let function = Function {
            entry: 0x8c01_0000,
            blocks: vec![Block {
                addr: 0x8c01_0000,
                insns: vec![
                    crate::sh4::decode::decode(0x6013, 0x8c01_0000), // mov r1, r0
                    crate::sh4::decode::decode(0x302C, 0x8c01_0002), // add r2, r0
                    crate::sh4::decode::decode(0x6303, 0x8c01_0004), // mov r0, r3
                ],
                end: End::Return {
                    delay: Some(crate::sh4::decode::decode(0x0009, 0x8c01_0008)),
                    from_exception: false,
                },
            }],
        };
        let generated = emit_function(&function);
        assert_eq!(generated.matches("cpu.steps = cpu.steps.wrapping_add(").count(), 1, "{generated}");
        assert!(generated.contains("cpu.steps = cpu.steps.wrapping_add(4);"), "{generated}");
        assert_eq!(generated.matches("cpu.mem.tick_video(").count(), 1, "{generated}");
        assert!(generated.contains("cpu.mem.tick_video(4);"), "{generated}");
    }

    #[test]
    fn emit_function_keeps_internal_loops_inside_function_with_irq_exit() {
        let function = Function {
            entry: 0x8c01_0000,
            blocks: vec![
                Block {
                    addr: 0x8c01_0000,
                    insns: vec![crate::sh4::decode::decode(0x4510, 0x8c01_0000)], // dt r5
                    end: End::Branch {
                        target: 0x8c01_0000,
                        cond: Some(false),
                        fallthrough: 0x8c01_0004,
                        delay: None,
                    },
                },
                Block {
                    addr: 0x8c01_0004,
                    insns: vec![],
                    end: End::Return { delay: None, from_exception: false },
                },
            ],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("let mut budget: u32 = 128;"), "{generated}");
        assert!(generated.contains("if budget == 0 || cpu.mem.irq_pending()"), "{generated}");
        assert!(
            generated.contains("if take { cpu.pc = 0x8c010000; } else { cpu.pc = 0x8c010004; }"),
            "{generated}"
        );
    }

    #[test]
    fn race_path_audit_opcodes_emit_without_aot_fault() {
        let cases = [
            (0xCA01u16, "cpu.r[0] ^= 0x1u32;"),
            (0x264Du16, "cpu.r[6] = (cpu.r[4] << 16) | (cpu.r[6] >> 16);"),
            (0x0CC3u16, "cpu.mem.write32(cpu.r[12], cpu.r[0]);"),
            (0x2354u16, "cpu.mem.write8(cpu.r[3], cpu.r[5] as u8);"),
            (0x2735u16, "cpu.mem.write16(cpu.r[7], cpu.r[3] as u16);"),
            (0x0018u16, "cpu.set_t(true);"),
            (0x3545u16, "cpu.mach = (dmulu_p >> 32) as u32;"),
            (0x354Du16, "cpu.mach = (dmuls_p >> 32) as u32;"),
        ];
        for (raw, expected) in cases {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x8c18_c410);
            emit_insn(&insn, 0x8c18_c410, false, &mut generated);
            assert!(
                generated.contains(expected),
                "raw 0x{raw:04x} ({:?}) emitted:\n{generated}",
                insn.op
            );
            assert!(
                !generated.contains("aot_fault"),
                "raw 0x{raw:04x} ({:?}) emitted aot_fault:\n{generated}",
                insn.op
            );
        }
    }
