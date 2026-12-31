    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_register_moves() {
        // Mirrors the target callsite: literal target in R3, two unrelated
        // register moves and an immediate setup, then JSR @R3.
        let make_image = |move_word| {
            let mut words = vec![
                0xD304, // MOV.L @(disp,PC),R3; literal slot at BASE + 20
                move_word, 0x6783, // MOV R8,R7
                0xE601, // MOV #1,R6
                0x430B, // JSR @R3
                0x54F1, // delay slot
                0x000B, 0x0009, // continuation
                0x0000, 0x0000, // align/fill before literal slot
                0x0030, 0x8C01, // target 0x8C010030
            ];
            words.resize(24, 0x0009);
            words.extend([0x000B, 0x0009]);
            image(&words)
        };

        let entries: Vec<_> = discover(&make_image(0x65D3), BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);

        // MOV R4,R3 clobbers the loaded target and must prevent discovery.
        let clobbered: Vec<_> = discover(&make_image(0x6343), BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(clobbered, [BASE]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_displacement_load() {
        // Mirrors the Sega GT callsite: R3 holds the literal target, while
        // MOV.L @(12,R15),R7 loads an unrelated stack argument before JSR.
        let make_image = |load_word| {
            let mut words = vec![
                0xD304, // MOV.L @(disp,PC),R3; literal slot at BASE + 20
                0x2F26, // MOV.L R2,@-R15
                load_word, 0x430B, // JSR @R3
                0x54F4, // delay slot
                0x000B, // continuation
                0x0009, 0x0000, 0x0000, 0x0000, // align/fill
                0x0030, 0x8C01, // target 0x8C010030
            ];
            words.resize(24, 0x0009);
            words.extend([0x000B, 0x0009]);
            image(&words)
        };

        let functions = discover_from(&make_image(0x57F3), BASE, &[BASE], 2);
        let entries: Vec<_> = functions.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);
        let call_block = functions[0]
            .blocks
            .iter()
            .find(|block| matches!(&block.end, super::End::CallReg { reg: 3, .. }))
            .expect("caller instructions should be in one JSR block");
        assert!(call_block
            .insns
            .iter()
            .any(|insn| insn.op == super::Op::MovLLoadPc && insn.n == 3));
        assert!(call_block
            .insns
            .iter()
            .any(|insn| insn.op == super::Op::MovLStoreDec && insn.n == 15));
        assert!(call_block
            .insns
            .iter()
            .any(|insn| insn.op == super::Op::MovLLoadDisp && insn.n == 7));

        // The target ranks second from this caller: a one-function cap excludes it,
        // while a cap of two includes it. The real PAL run had 1511 functions under
        // its configured cap of 3000, so that run was not capped.
        let capped: Vec<_> = discover_from(&make_image(0x57F3), BASE, &[BASE], 1)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(capped, [BASE]);

        // The same load into R3 overwrites the literal target and must stop discovery.
        let clobbered: Vec<_> = discover_from(&make_image(0x53F3), BASE, &[BASE], 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(clobbered, [BASE]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_fpu_register_ops() {
        // Same-dump Sega GT shape: D234 loads R2; FMOV register-only/FPU
        // operations preserve R2; JSR @R2 follows. The delayed store is not
        // part of the preceding instruction list used for target resolution.
        let base = 0x8C14_A5AC;
        let target: u32 = 0x8C17_5A78;
        let make_image = |middle: u16| {
            let mut data = vec![0u8; (target - base + 2) as usize];
            for (index, word) in [0xD234, 0xF43A, middle, 0x420B, 0xF427].iter().enumerate() {
                data[index * 2..index * 2 + 2].copy_from_slice(&word.to_le_bytes());
            }
            // D234's literal slot is ((PC + 4) & ~3) + 0x34*4 = base+0xD4.
            data[0xD4..0xD8].copy_from_slice(&target.to_le_bytes());
            let target_off = (target - base) as usize;
            data[target_off..target_off + 2].copy_from_slice(&0xD418u16.to_le_bytes());
            data
        };

        let data = make_image(0xF266);
        let caller = build_function(&data, base, base, 10);
        let call_block = caller.blocks.iter().find(|block| {
            matches!(&block.end, End::CallReg { reg: 2, .. })
        }).expect("fixture should decode as JSR @R2");
        assert_eq!(call_block.insns.iter().map(|insn| insn.raw).collect::<Vec<_>>(), [0xD234, 0xF43A, 0xF266]);
        assert_eq!(call_block.insns[0].d as u32, base + 0xD4);
        assert_eq!(block_literal_target(&data, base, call_block, 2), Some(target));
        let functions = discover_from(&data, base, &[base], 10);
        let entries: Vec<_> = functions.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [base, target]);

        let clobbered = discover_from(&make_image(0xE200), base, &[base], 10);
        let entries: Vec<_> = clobbered.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [base]);
    }

    #[test]
    fn aot_discovery_prioritizes_reachable_code_over_pending_seeds() {
        let data = image(&[
            0x0009, 0xD202, 0xD303, 0x422B, 0x0009, 0x0000, 0x0010, 0x8C01, 0x000B, 0x0009, 0x000B,
            0x0009,
        ]);
        for seeds in [
            vec![BASE, BASE + 0x14],
            vec![BASE, BASE + 0x14, BASE + 0x10],
        ] {
            let entries: Vec<_> = discover_from(&data, BASE, &seeds, 2)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE, BASE + 0x10]);
            let entries: Vec<_> = discover_from(&data, BASE, &seeds, 4)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE, BASE + 0x10, BASE + 0x14]);
        }
        let direct = image(&[0xB002, 0x0009, 0x000B, 0x0009, 0x000B, 0x0009]);
        let entries: Vec<_> = discover_from(&direct, BASE, &[BASE, BASE + 4], 2)
            .into_iter()
            .map(|f| f.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 8]);
    }

    #[test]
    fn aot_discovery_does_not_follow_a_clobbered_literal_target() {
        for transfer in [0x420B, 0x422B] {
            let data = image(&[
                0xD202, 0x6233, transfer, 0x0009, 0x000B, 0x0009, 0x0010, 0x8C01, 0x000B, 0x0009,
            ]);
            let entries: Vec<_> = discover(&data, BASE, BASE, 10)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE], "transfer {transfer:#06x}");
        }
    }

    #[test]
    fn aot_discovery_rejects_truncated_literals_and_invalid_targets() {
        for literal in [&[0x0010][..], &[0x0001, 0x8C01], &[0x0200, 0x8C01]] {
            let mut data = image(&[0xD202, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000]);
            data.extend(image(literal));
            let entries: Vec<_> = discover(&data, BASE, BASE, 10)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE], "literal words: {literal:?}");
            assert!(scan_seeds(&data, BASE, 10).is_empty());
        }
    }

    #[test]
    fn braf_discovery_handles_mov_imm_bound_like_sega_gt_mode_switch() {
        // Exact Sega GT 0x8c054e00 pattern: MOV #2,R1; CMP/HS R1,R0; BF +2; BRA default; NOP;
        // SHLL R0; MOV R0,R1; MOVA table,R0; MOV.W @(R0,R1),R0; BRAF R0; NOP
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0xE102; // MOV #2, R1 (MovImm)
        words[1] = 0x3012; // CMP/HS R1, R0
        words[2] = 0x8B01; // BF BASE+0x0A
        words[3] = 0xA023; // BRA BASE+0x50
        words[4] = 0x0009; // NOP
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0, R1
        words[7] = 0xC704; // MOVA BASE+0x20, R0
        words[8] = 0x001D; // MOV.W @(R0,R1), R0
        words[9] = 0x0023; // BRAF R0 (base = BASE+0x16)
        words[10] = 0x0009; // NOP
        words[16] = 0x001A; // case 0 -> BASE+0x30
        words[17] = 0x002A; // case 1 -> BASE+0x40
        words[24] = 0x000B; // RTS at BASE+0x30
        words[32] = 0x000B; // RTS at BASE+0x40
        words[40] = 0x000B; // RTS at BASE+0x50
        let function = build_function(&image(&words), BASE, BASE, 64);
        assert!(function.blocks.iter().any(|b| b.addr == BASE + 0x30));
        assert!(function.blocks.iter().any(|b| b.addr == BASE + 0x40));
    }

    #[test]
    fn scan_seeds_discovers_stsl_pr_and_callee_push_prologues() {
        // 0x8c070804 (4-byte aligned) + 0x8c0ad866 (2-byte aligned) patterns:
        // sts.l pr, @-r15 (0x4F22); add #-8, r15 (0x7FF8)
        // plus mov.l r8, @-r15 (0x2F86); sts.l pr, @-r15 (0x4F22)
        let data = image(&[
            0x000B, 0x0009, // rts; nop at BASE
            0x4F22, 0x7FF8, // sts.l pr, @-r15; add #-8, r15 at BASE+4 (4-byte aligned)
            0x000B, 0x0009, // rts; nop at BASE+8
            0x0009,         // pad 2 bytes so next prologue is at BASE+14 (2-byte aligned, % 4 == 2)
            0x4F22, 0x7FF8, // sts.l pr, @-r15; add #-8, r15 at BASE+14
            0x000B, 0x0009, // rts; nop at BASE+18
            0x2F86, 0x4F22, // mov.l r8, @-r15; sts.l pr, @-r15 at BASE+22 (2-byte aligned)
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4, BASE + 14, BASE + 22]);
    }

    #[test]
    fn scan_seeds_discovers_leaf_sp_alloc_prologues_like_sega_gt_0x8c0a89ba() {
        let data = image(&[
            0x000B, 0x0009, // rts; nop at BASE
            0x7FF8, 0x63F3, // add #-8,r15; mov r15,r3 at BASE+4 (after rts)
            0x7F08, 0x000B, 0x0009, // add #8,r15; rts; nop
            0x7FF8, 0x63F3, // BASE+14 (after rts, 2-byte aligned)
            0x000B, 0x0009, // rts; nop
            0x8F62, 0x8C05, // literal pool word 0x8c058f62 at BASE+22
            0x7FF8, 0x63F3, // BASE+26: 2-byte aligned after literal (mid-pool) -> rejected
            0x0009,
            0x8F62, 0x8C05, // literal at BASE+32
            0x7FF8, 0x63F3, // BASE+36 (4-byte aligned after literal)
            0x7FF8, 0x6233, // add #-8,r15 mid-function without mov from r15 -> rejected
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4, BASE + 14, BASE + 36]);
    }

    #[test]
    fn scan_seeds_discovers_sts_pr_followed_by_mova() {
        let data = image(&[
            0x000B, 0x0009, // rts; nop
            0x4F22, 0xC723, // sts.l pr,@-r15; mova @(disp,pc),r0 (like 0x8c02318c)
            0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4]);
    }

    #[test]
    fn scan_seeds_discovers_leaf_sp_store_like_0x8c09978c() {
        let data = image(&[
            0x978C, 0x8C09, // literal pool word 0x8c09978c
            0x7FFC, 0x2F42, // add #-4,r15; mov.l r4,@r15
            0x7F04, 0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4]);
    }

    #[test]
    fn scan_seeds_discovers_leaf_sp_disp_store_like_0x8c09b970() {
        let data = image(&[
            0xFB92, 0x8C0B, // literal pool word 0x8c0bfb92
            0x7FF8, 0x1F41, // add #-8,r15; mov.l r4,@(4,r15)
            0x2F52, 0x7F08, 0x000B, 0x0009,
            0x7FF8, 0x1F41, // immediately after rts; nop (like 0x8c09b97c)
            0x2F52, 0x7F08, 0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4, BASE + 16]);
    }

    #[test]
    fn scan_seeds_discovers_tiny_leaf_after_rts_like_0x8c196292() {
        let data = image(&[
            0x345C, 0x000B, 0x2461, // add r5,r4; rts; mov.w r6,@r4 (0x8c19628c)
            0x345C, 0x000B, 0x2461, // add r5,r4; rts; mov.w r6,@r4 (0x8c196292)
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 6]);
    }

    #[test]
    fn scan_seeds_discovers_large_sp_alloc_prologue_like_0x8c0a9344() {
        let data = image(&[
            0x4F22, 0x906F, 0x3F0C, // sts.l pr,@-r15; mov.w @(disp,pc),r0; add r0,r15
            0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE]);
    }

    #[test]
    fn scan_seeds_discovers_scheduled_callee_push_after_rts_like_0x8c151256() {
        let data = image(&[
            0x000B, 0x6EF6, // rts; mov.l @r15+,r14
            0x2FE6, 0xE004, 0x2FD6, 0x2FC6, // mov.l r14,@-r15; mov #4,r0; mov.l r13,@-r15; mov.l r12,@-r15
            0x000B, 0x0009,
        ]);
        let seeds = scan_seeds(&data, BASE, 10);
        assert!(seeds.contains(&(BASE + 4)), "expected BASE+4 in {seeds:?}");
    }

    #[test]
    fn scan_seeds_discovers_scheduled_callee_push_without_rts_like_0x8c1bd360() {
        let data = image(&[
            0x0009, 0x0009,
            0x2FE6, 0x6E43, 0x2FD6, 0x4F22, // mov.l r14,@-r15; mov r4,r14; mov.l r13,@-r15; sts.l pr,@-r15
            0x000B, 0x0009,
        ]);
        let seeds = scan_seeds(&data, BASE, 10);
        assert!(seeds.contains(&(BASE + 4)), "expected BASE+4 in {seeds:?}");
    }
