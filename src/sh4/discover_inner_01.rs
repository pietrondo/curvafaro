    use super::{block_literal_facts, block_literal_target, build_function, discover, discover_from, scan_seeds, End};

    const BASE: u32 = 0x8C01_0000;

    fn image(words: &[u16]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    #[test]
    fn braf_discovery_records_rn_and_pc_plus_four_base() {
        let data = image(&[0x0023, 0x0009, 0x0009, 0x0009]);
        let function = build_function(&data, BASE, BASE, 8);
        assert!(matches!(
            function.blocks[0].end,
            End::Braf { reg: 0, base, delay: Some(_) } if base == BASE + 4
        ));
    }

    #[test]
    fn braf_discovery_adds_bounded_switch_targets_and_call_continuations() {
        // A guarded two-entry switch: CMP/HS + BF bounds the index, then the
        // code scales it, loads a signed word offset, and dispatches via BRAF.
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0x910A; // MOV.W @(PC,disp),R1; bound literal at BASE+0x18
        words[1] = 0x3012; // CMP/HS R1,R0; BF below is taken for index < bound
        words[2] = 0x8B01; // BF BASE+0x0A (switch dispatch)
        words[3] = 0xA023; // BRA BASE+0x50 (out-of-range path)
        words[4] = 0x0009; // BRA delay slot
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0,R1
        words[7] = 0xC704; // MOVA BASE+0x20,R0
        words[8] = 0x001D; // MOV.W @(R0,R1),R0
        words[9] = 0x0023; // BRAF @R0; target base = BASE+0x16
        words[10] = 0x0009; // delay slot
        words[12] = 2; // table bound
        words[16] = 0x001A; // BASE+0x16 -> BASE+0x30
        words[17] = 0x002A; // BASE+0x16 -> BASE+0x40
        words[24] = 0x420B; // first case: JSR @R2
        words[25] = 0x0009; // delay slot
        words[26] = 0x000B; // post-call continuation: RTS
        words[27] = 0x0009; // delay slot
        words[32] = 0x6333; // second case: MOV R3,R3
        words[33] = 0x000B; // RTS
        words[34] = 0x0009; // delay slot
        words[40] = 0x000B; // out-of-range path RTS
        words[41] = 0x0009; // delay slot

        let function = build_function(&image(&words), BASE, BASE, 64);
        let has_block = |addr| function.blocks.iter().any(|block| block.addr == addr);
        assert!(has_block(BASE + 0x30), "first table case must be discovered");
        assert!(has_block(BASE + 0x34), "JSR continuation must be discovered");
        assert!(has_block(BASE + 0x40), "second table case must be discovered");
    }

    #[test]
    fn braf_discovery_rejects_non_positive_signed_switch_bound() {
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0x910A; // MOV.W @(PC,disp),R1; signed bound literal at BASE+0x18
        words[1] = 0x3012; // CMP/HS R1,R0
        words[2] = 0x8B01; // BF BASE+0x0A (switch dispatch)
        words[3] = 0xA023; // BRA BASE+0x50 (out-of-range path)
        words[4] = 0x0009; // BRA delay slot
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0,R1
        words[7] = 0xC704; // MOVA BASE+0x20,R0
        words[8] = 0x001D; // MOV.W @(R0,R1),R0
        words[9] = 0x0023; // BRAF @R0; target base = BASE+0x16
        words[10] = 0x0009; // delay slot
        words[12] = 0xFFFF; // MOV.W sign-extends this to -1, not a 65535-entry table
        words[16] = 0x001A; // Would target BASE+0x30 if misread as unsigned
        words[24] = 0x000B; // RTS at the misleading table target
        words[25] = 0x0009; // delay slot
        words[40] = 0x000B; // out-of-range path RTS
        words[41] = 0x0009; // delay slot

        let function = build_function(&image(&words), BASE, BASE, 64);
        assert!(
            !function.blocks.iter().any(|block| block.addr == BASE + 0x30),
            "a non-positive signed bound must not enumerate table entries"
        );
    }

    #[test]
    fn braf_discovery_rejects_switch_table_truncated_after_valid_entry() {
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0x910A; // MOV.W @(PC,disp),R1; bound literal at BASE+0x18
        words[1] = 0x3012; // CMP/HS R1,R0
        words[2] = 0x8B01; // BF BASE+0x0A (switch dispatch)
        words[3] = 0xA023; // BRA BASE+0x50 (out-of-range path)
        words[4] = 0x0009; // BRA delay slot
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0,R1
        words[7] = 0xC711; // MOVA BASE+0x54,R0 (table has only two words left)
        words[8] = 0x001D; // MOV.W @(R0,R1),R0
        words[9] = 0x0023; // BRAF @R0; target base = BASE+0x16
        words[10] = 0x0009; // delay slot
        words[12] = 3; // declares three entries, but only two table words remain
        words[24] = 0x000B; // first valid entry would target this case
        words[25] = 0x0009; // delay slot
        words[32] = 0x000B; // second valid entry would target this case
        words[33] = 0x0009; // delay slot
        words[40] = 0x000B; // out-of-range path RTS
        words[41] = 0x0009; // delay slot
        words[42] = 0x001A; // first available table word -> BASE+0x30
        words[43] = 0x002A; // second available table word -> BASE+0x40

        let function = build_function(&image(&words), BASE, BASE, 64);
        assert!(
            !function.blocks.iter().any(|block| block.addr == BASE + 0x30),
            "a truncated table must not enqueue even its valid first entry"
        );
        assert!(
            !function.blocks.iter().any(|block| block.addr == BASE + 0x40),
            "a truncated table must not enqueue its available prefix"
        );
    }

    #[test]
    fn aot_discovery_translates_call_continuations_after_delay_slots() {
        for call in [0xB002, 0x420B] {
            let data = image(&[call, 0x0009, 0x000B, 0x0009, 0x000B, 0x0009]);
            let functions = discover(&data, BASE, BASE, 10);
            let block_addresses: Vec<_> =
                functions[0].blocks.iter().map(|block| block.addr).collect();
            assert_eq!(block_addresses, [BASE, BASE + 4], "call {call:#06x}");
        }
    }

    #[test]
    fn aot_discovery_reads_little_endian_target_from_call_literal_slot() {
        let data = image(&[
            0xD202, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0010, 0x8C01, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|f| f.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x10]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 0x10]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_mova_r0_setup() {
        // Same caller pattern as Sega GT at 0x8C14A5F6: R3 holds the literal
        // target, while MOVA changes only R0 before JSR @R3.
        let base = 0x8C14_A5F6u32;
        let target = 0x8C18_26FAu32;
        let literal = 0x8C14_A6A4u32;
        let mut data = vec![0; (target - base) as usize + 2];
        for (addr, raw) in [(base, 0xD32B_u16), (base + 2, 0xC729), (base + 4, 0x430B), (base + 6, 0xF408), (target, 0x4F22)] {
            let offset = (addr - base) as usize;
            data[offset..offset + 2].copy_from_slice(&raw.to_le_bytes());
        }
        let offset = (literal - base) as usize;
        data[offset..offset + 4].copy_from_slice(&target.to_le_bytes());
        let entries: Vec<_> = discover(&data, base, base, 8)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [base, target]);

        // The same MOVA does clobber a pending literal target when JSR uses R0.
        let mut clobbered = data;
        clobbered[0..2].copy_from_slice(&0xD02B_u16.to_le_bytes());
        clobbered[4..6].copy_from_slice(&0x400B_u16.to_le_bytes());
        let entries: Vec<_> = discover(&clobbered, base, base, 8)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [base]);
    }

    #[test]
    fn aot_discovery_follows_literal_loaded_jump_past_other_register_load() {
        let data = image(&[
            0x0009, 0xD202, 0xD303, 0x422B, 0x0009, 0x0000, 0x0010, 0x8C01, 0x000B, 0x0009, 0x0000,
            0x0000,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|f| f.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x10]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_add_immediate() {
        // Mirrors the Sega GT callsite: MOV.L loads R2, ADD #16,R3, then
        // JSR @R2. The arithmetic must not invalidate R2's literal target.
        let data = image(&[
            0xD203, 0x7310, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x20]);

        let clobbered = image(&[
            0xD203, 0x7210, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }

    #[test]
    fn aot_discovery_keeps_call_target_across_and_imm_on_r0() {
        // The PAL caller loads its JSR target into R3, then updates R0 with
        // MOV.L/ADD/AND before JSR @R3. AND #imm only writes R0.
        let target = BASE + 0x40;
        let mut words = vec![0x0009; 34];
        words[0] = 0xD307; // MOV.L @(disp,PC),R3; literal at BASE+0x20
        words[1] = 0x60E2; // MOV.L @R14,R0
        words[2] = 0x7001; // ADD #1,R0
        words[3] = 0xC901; // AND #1,R0
        words[4] = 0x22D2; // MOV.L R2,@R13
        words[5] = 0x430B; // JSR @R3
        words[6] = 0x6403; // delay slot: MOV R0,R4
        words[7] = 0x000B; // continuation: RTS
        words[8] = 0x0009;
        words[16] = target as u16;
        words[17] = (target >> 16) as u16;
        words[32] = 0x000B; // target entry: RTS
        words[33] = 0x0009;

        let data = image(&words);
        let functions = discover_from(&data, BASE, &[BASE], 10);
        let entries: Vec<_> = functions.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [BASE, target]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_register_add() {
        // Sega GT loads the JSR target into R3, then adjusts other registers
        // before the call (including ADD R12,R2 at 0x8C16B372).
        let make_image = |arithmetic| {
            let mut words = vec![
                0xD307, // MOV.L @(disp,PC),R3; literal slot at BASE + 0x20
                arithmetic, // ADD to R2 in the real sequence; R3 must survive
                0x34CC, // ADD R12,R4; unrelated to the pending R3 target
                0x430B, // JSR @R3
                0x34CC, // delay slot
                0x000B, 0x0009, // continuation
            ];
            words.resize(16, 0x0000); // align/fill before literal slot
            words.extend([0x0030, 0x8C01]); // target 0x8C010030
            words.resize(24, 0x0009);
            words.extend([0x4F22, 0x0009]); // valid code at target
            image(&words)
        };
        let data = make_image(0x32CC);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);

        // Arithmetic that writes the actual jump register must invalidate it.
        let clobbered = make_image(0x33CC);
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }
    #[test]
    fn aot_discovery_keeps_literal_target_across_an_immediate_compare() {
        // Sega GT at 0x8C16B56C loads a callback into R11, compares R8 with an
        // immediate and branches; the comparison must not drop the pending
        // target, or JSR @R11 at 0x8C16B596 stays untranslated.
        const CALLER: u32 = 0x8C16_B560;
        const TARGET: u32 = 0x8C16_B64C;

        let mut words = vec![0x0009u16; 10];
        words[0] = 0xDB3E; // MOV.L @(disp,PC),R11 -> literal slot at CALLER + 0xFC
        words[2] = 0x8801; // CMP/EQ #1,R8
        words[3] = 0x8902; // BT to the JSR block at CALLER + 0x0E
        words[4] = 0xE700; // delay slot: MOV #0,R7
        words[5] = 0x000B; // fallthrough path: RTS
        words[7] = 0x4B0B; // JSR @R11
        words[9] = 0x000B; // RTS
        words.resize(0x76, 0x0009);
        words.extend([0x000B, 0x0009]); // valid code at the target
        words.resize(0x7E, 0x0009);
        words.extend([0xB64C, 0x8C16]); // literal target
        words.resize(0x82, 0x0009);

        let entries: Vec<_> = discover(&image(&words), CALLER, CALLER, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert!(entries.contains(&TARGET), "{entries:?}");
    }

    #[test]
    fn aot_discovery_keeps_callee_saved_literal_target_across_a_call() {
        // Sega GT at 0x8C16B56C loads a callback into R11, calls another
        // function, then uses JSR @R11. R11 is callee-saved in the SH-4 ABI,
        // so the target survives the call; a caller-saved register does not.
        const CALLER: u32 = 0x8C19_4200;
        const TARGET: u32 = 0x8C19_42EC;

        fn caller_image(load: u16, call: u16) -> Vec<u8> {
            let mut words = vec![0x0009u16; 8];
            words[0] = load; // MOV.L @(disp,PC),Rn -> literal slot at CALLER + 0xFC
            words[2] = 0x4C0B; // JSR @R12; the callee may clobber R0-R7 only
            words[4] = call; // JSR @Rn
            words[6] = 0x000B; // RTS
            words.resize(0x76, 0x0009);
            words.extend([0x000B, 0x0009]); // valid code at the target
            words.resize(0x7E, 0x0009);
            words.extend([0x42EC, 0x8C19]); // literal target
            words.resize(0x82, 0x0009);
            image(&words)
        }

        let entries: Vec<_> = discover(&caller_image(0xDB3E, 0x4B0B), CALLER, CALLER, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert!(entries.contains(&TARGET), "{entries:?}");

        // R0 is caller-saved: the same shape must not keep the target.
        let entries: Vec<_> = discover(&caller_image(0xD03E, 0x400B), CALLER, CALLER, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert!(!entries.contains(&TARGET), "{entries:?}");
    }

    #[test]
    fn aot_discovery_carries_literal_target_across_branch_loop_to_indirect_call() {
        let make_image = |middle| {
            let mut words = vec![
                0x430B, // Earlier JSR whose continuation begins the literal-load block
                0x0009, // delay slot
                0xDB3E, // MOV.L @(disp,PC),R11; literal slot at BASE + 0x100
                0x6A43, // MOV R4,R10
                0x7A10, // ADD #16,R10
                0x6543, // MOV R4,R5
                0x6C43, // MOV R4,R12
                0x6D43, // MOV R4,R13
                0x9236, // MOV.W @(disp,PC),R2
                0x60E2, // MOV.L @R14,R0
                0x63D2, // MOV.L @R13,R3
                0x320C, // ADD R0,R2
                0x323C, // ADD R3,R2
                0x6120, // MOV.B @R2,R1
                middle, // NOP normally; clobber R11 before either branch path
                0x2118, // TST R1,R1
                0x8905, // BT to the JSR block at BASE + 0x2C
                0x0009,
                0xAFFC, // BRA back to the BT block, forming a loop
                0x0009, // delay slot
                0x0009, 0x0009, 0x0009,
                0x4B0B, // JSR @R11
                0x0009, // delay slot
                0x000B, 0x0009, // continuation returns before the literal pool
            ];
            words.resize(128, 0x0009);
            words.extend([0x0180, 0x8C01]); // target 0x8C010180
            words.resize(192, 0x0009);
            words.extend([0x000B, 0x0009]); // valid code at target
            image(&words)
        };

        let data = make_image(0x0009);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x180]);

        // A definition on the loop path invalidates the target at the join.
        let clobbered = make_image(0xEB01); // MOV #1,R11
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }

    #[test]
    fn aot_discovery_tracks_pal_literal_through_real_loop_blocks_and_call_continuation() {
        // PAL caller at 0x8C194690: the initial JSR returns at 0x8C194696,
        // where R11 is loaded from 0x8C194734. The BT/BF.S loop then reaches
        // JSR @R11 at 0x8C1946B4. A separate path that overwrites R11 must
        // invalidate the cross-block target.
        let base = 0x8C19_4680u32;
        let entry = base + 0x10;
        let call_target = 0x8C19_5E1Cu32;
        let literal = base + 0xB4;
        let mut words = vec![0x0009; ((call_target - base) / 2 + 2) as usize];
        let put = |words: &mut [u16], addr: u32, raw: u16| {
            words[((addr - base) / 2) as usize] = raw;
        };
        for (addr, raw) in [
            (entry, 0xE300),        // MOV #0,R3
            (entry + 2, 0x400B),    // JSR @R0; continuation 0x8C194696
            (entry + 4, 0x0009),    // delay slot
            (base + 0x16, 0xE400),  // harmless setup at 0x8C194696
            (base + 0x18, 0xDB26),  // MOV.L @(PC),R11 -> 0x8C194734
            (base + 0x1A, 0x6A43),  // MOV R4,R10
            (base + 0x1C, 0x7A10),  // ADD #16,R10
            (base + 0x1E, 0x6543),  // MOV R4,R5
            (base + 0x20, 0x6C43),  // MOV R4,R12
            (base + 0x22, 0x6D43),  // MOV R4,R13
            (base + 0x24, 0x9236),  // MOV.W @(PC),R2
            (base + 0x26, 0x60E2),  // MOV.L @R14,R0
            (base + 0x28, 0x63D2),  // MOV.L @R13,R3
            (base + 0x2A, 0x320C),  // ADD R0,R2
            (base + 0x2C, 0x323C),  // ADD R3,R2
            (base + 0x2E, 0x6120),  // MOV.B @R2,R1
            (base + 0x30, 0x2118),  // TST R1,R1
            (base + 0x32, 0x8901),  // BT 0x8C1946B8
            (base + 0x34, 0x4B0B),  // JSR @R11 at 0x8C1946B4
            (base + 0x36, 0x64C2),  // delay slot
            (base + 0x38, 0x7D04),  // loop body
            (base + 0x3A, 0x3DA2),
            (base + 0x3C, 0x8FF2),  // BF/S 0x8C1946A4
            (base + 0x3E, 0x7C04),  // delay slot
            (call_target, 0x4F22),  // valid target code
            (call_target + 2, 0x0009),
        ] {
            put(&mut words, addr, raw);
        }
        let slot_index = ((literal - base) / 2) as usize;
        words[slot_index..slot_index + 2]
            .copy_from_slice(&[(call_target & 0xFFFF) as u16, (call_target >> 16) as u16]);
        let data = image(&words);
        let function = build_function(&data, base, entry, 400);
        let facts = block_literal_facts(&data, base, &function);
        let jsr_index = function.blocks.iter().position(|block| block.addr == base + 0x34).unwrap();
        assert!(facts[jsr_index].as_ref().unwrap()[11].contains(&call_target));
        let entries: Vec<_> = discover_from(&data, base, &[entry], 16)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [entry, call_target]);

        // A definition on the only path before JSR must invalidate the target.
        put(&mut words, base + 0x2E, 0xEB01); // MOV #1,R11
        let clobbered = image(&words);
        let entries: Vec<_> = discover_from(&clobbered, base, &[entry], 16)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [entry]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_register_loads_and_move() {
        // The second unrelated setup instruction writes R2, while the call
        // target remains in R1 (the Sega GT callsite shape).
        let data = image(&[
            0xD103, 0xE201, 0xD302, 0x410B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x20]);

        let clobbered = image(&[
            0xD103, 0xE101, 0xD302, 0x410B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_stack_argument_stores() {
        // The target is loaded into R3, then stack arguments are stored
        // before JSR @R3. Those stores do not clobber the call register.
        let mut words = vec![
            0xD304, // MOV.L @(disp,PC),R3; literal slot at BASE + 20
            0x1F51, 0x1F52, 0x1F53, 0x1F54, // MOV.L R5,@(disp,R15)
            0x430B, // JSR @R3
            0x0009, // delay slot
            0x000B, 0x0009, // continuation (RTS, NOP)
            0x0000, // align/fill before literal slot
            0x0030, 0x8C01, // target 0x8C010030
        ];
        words.resize(24, 0x0009);
        words.extend([0x000B, 0x0009]);
        let data = image(&words);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);
    }

