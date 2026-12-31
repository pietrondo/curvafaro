    #[test]
    fn store_queue_pref_flushes_to_ram_ta_and_vram64() {
        let mut mem = Memory::new();
        // QACR0 = area 3 (RAM: 0x0C)
        mem.write32(0xFF00_0038, 0x0C);
        for i in 0..8u32 {
            mem.write32(0xE000_2000 + i * 4, 0x100 + i);
        }
        mem.pref(0xE000_2000);
        assert_eq!(mem.sq_flush_count, 1);
        assert_eq!(mem.read32(0x8C00_2000), 0x100);
        assert_eq!(mem.read32(0x8C00_201C), 0x107);

        // QACR1 = area 4 (TA FIFO: 0x10)
        let unmapped_before = mem.unmapped_total;
        mem.write32(0xA05F_8144, 0x8000_0000);
        let unmapped_after_init = mem.unmapped_total;
        mem.write32(0xFF00_003C, 0x10);
        mem.write32(0xE000_0020, 0x8000_0000); // opaque polygon header
        for i in 1..8u32 {
            mem.write32(0xE000_0020 + i * 4, 0);
        }
        mem.pref(0xE000_0020);
        assert_eq!(mem.ta_fifo.len(), 1);

        // QACR0 = area 4 (64-bit VRAM: 0x1100_0000)
        mem.write32(0xFF00_0038, 0x10);
        mem.write32(0xE100_1000, 0xDEAD_BEEF);
        mem.pref(0xE100_1000);
        assert_eq!(mem.read32(0xA400_1000), 0xDEAD_BEEF);
        assert_eq!(unmapped_before, 0);
        assert_eq!(mem.unmapped_total, unmapped_after_init);
    }

    #[test]
    fn area3_ram_mirrors_alias_16mb_main_ram() {
        let mut mem = Memory::new();
        mem.write32(0x8C5B_0000, 0x1357_9BDF);
        for alias in [0x8D5B_0000u32, 0x8E5B_0000, 0x8F5B_0000, 0xAE5B_0000, 0x0E5B_0000] {
            assert_eq!(mem.read32(alias), 0x1357_9BDF, "alias {alias:#x}");
        }
        mem.write32(0x8E5B_0004, 0x2468_ACE0);
        assert_eq!(mem.read32(0x8C5B_0004), 0x2468_ACE0);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn ta_framing_handles_textured_headers_sprites_and_double_buffer() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        // Frame 0 into ISP_BASE = 0x0000_0000
        mem.write32(0xA05F_8128, 0x0000_0000);
        mem.write32(0xA05F_8144, 0x8000_0000);
        // Textured sprite (para 5, bit 3) + 64-byte vertex + EOL
        submit_ta_fixture(&mut mem, &[
            [0xA000_0008, 0, 0, 0, 0, 0, 0, 0],
            [0xF000_0000, 0, 0, 0, 0, 0, 0, 0],
            [0; 8], // 2nd half of 64B sprite vertex (must not fire EOL)
        ]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 0);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
        mem.write32(istnrm, ch2 | (1 << 7));

        // Frame 1 into ISP_BASE = 0x0040_0000 must not erase frame 0 stream.
        mem.write32(0xA05F_8128, 0x0040_0000);
        mem.write32(0xA05F_8144, 0x8000_0000);
        assert_eq!(mem.ta_streams.get(&0x0000_0000).map(Vec::len), Some(4));
        assert_eq!(mem.ta_streams.get(&0x0040_0000).map(Vec::len), Some(0));

        // 64-byte textured intensity+offset polygon header (col=2, tex=1, off=1 -> 0x2C) followed by 0 EOL
        submit_ta_fixture(&mut mem, &[
            [0x8000_002C, 0, 0, 0, 0, 0, 0, 0],
            [0; 8], // 2nd half of 64B header (must not fire EOL)
        ]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 0);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
    }

    #[test]
    fn ta_framing_matches_flycast_32b_header_for_untextured_offset_and_twovol_intensity2() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;

        // Flycast ta.cpp:396-410: vol=0, col=2, tex=0, off=1 (0x8000_0024) is 32B Polygon Type 1.
        mem.write32(0xA05F_8128, 0x0000_0000);
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[
            [0x8000_0024, 0, 0, 0, 0x3F80_0000, 0x3F80_0000, 0x3F80_0000, 0x3F80_0000],
            [0xF000_0000, 0, 0, 0, 0, 0, 0x3F80_0000, 0],
        ]);
        // After 32B header + 32B vertex, TA must still be Active (not skip_next), so EOL fires immediately.
        assert_eq!(mem.read32(istnrm) & (1 << 7), 0);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
        mem.write32(istnrm, ch2 | (1 << 7));

        // Flycast ta.cpp:427-430: vol=1, col=3, tex=1 (0x8000_0078) is 32B Polygon Type 3 + 64B vertices.
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[
            [0x8000_0078, 0, 0, 0, 0, 0, 0, 0],
            [0xF000_0000, 0, 0, 0, 0, 0, 0, 0],
            [0xC122_3C53, 0, 0, 0, 0, 0, 0, 0], // 2nd half of 64B vertex (float -10.14, para=6 if misframed)
            [0; 8], // EOL
        ]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
    }

    #[test]
    fn ram_block_and_g2_copy_preserve_ram_vram_and_aica_regions() {
        let mut mem = Memory::new();
        let data: Vec<u8> = (0..64).map(|i| i as u8).collect();
        mem.write_ram_block(0x8C02_0000, &data);
        assert_eq!(&mem.ram[0x20000..0x20040], &data[..]);

        mem.g2_copy(0x8C02_0000, 0x8C03_0000, 64);
        assert_eq!(&mem.ram[0x30000..0x30040], &data[..]);

        mem.g2_copy(0x8C02_0000, 0xA400_0000, 64);
        assert_eq!(&mem.vram[..64], &data[..]);
        mem.g2_copy(0xA400_0000, 0xA401_0000, 64);
        assert_eq!(&mem.vram[0x10000..0x10040], &data[..]);

        mem.g2_copy(0x8C02_0000, 0xA080_0100, 64);
        assert_eq!(&mem.aica[0x100..0x140], &data[..]);
        mem.g2_copy(0xA080_0100, 0xA080_0200, 64);
        assert_eq!(&mem.aica[0x200..0x240], &data[..]);
        mem.g2_copy(0xA080_0100, 0x8C04_0000, 64);
        assert_eq!(&mem.ram[0x40000..0x40040], &data[..]);
        mem.g2_copy(0xA400_0000, 0xA080_0300, 64);
        assert_eq!(&mem.aica[0x300..0x340], &data[..]);
    }

    #[test]
    fn ta_empty_eol_with_sq_residue_raises_list_end_irq() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        mem.write32(0xA05F_8144, 0x8000_0000);
        // Observed in Sega GT at step 6,698,452,848: empty list 0 EOL with stale SQ words in [1..6].
        submit_ta_fixture(&mut mem, &[[
            0x0000_0000, 0xC880_0000, 0x2089_A4ED, 0x3F61_9B15,
            0x3F80_0002, 0x3F80_0002, 0x0000_0000, 0x0000_0000,
        ]]);
        assert_eq!(mem.read32(istnrm) & (1 << 7), 1 << 7);
    }
