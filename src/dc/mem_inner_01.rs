    use super::{
        Memory, Video, CCN_INTEVT_ADDRESS, DMAC_CHCR2, DMAC_DMAOR, DMAC_DMATCR2, DMAC_SAR2,
        SB_C2DLEN, SB_C2DSTAT, SB_C2DST,
    };

    /// La griglia delle righe deve coprire tutto il frame: se l'ultima riga
    /// finisce prima della fine del frame, il ciclo che avanza le righe non
    /// termina e il boot si blocca al primo vertical blank.
    #[test]
    fn il_frame_copre_tutte_le_righe() {
        let v = Video::new();
        assert_eq!(v.steps_per_frame, v.steps_per_line * v.lines());
    }

    /// Anche dopo che il gioco scrive i registri SPG la griglia delle righe
    /// deve coprire il frame: il clock video non deve poter ciclare all'infinito.
    #[test]
    fn la_scrivenura_spg_mantiene_la_griglia_alla_lunghezza_del_frame() {
        let mut v = Video::new();
        v.configure(0x0106_0359, 0x0015_0104, 0x0015_0104, 0);
        assert_eq!(v.steps_per_frame, v.steps_per_line * v.lines());
    }

    #[test]
    fn p4_intevt_and_physical_alias_share_one_masked_register() {
        let mut mem = Memory::new();
        mem.write32(CCN_INTEVT_ADDRESS, 0xFFFF_F320);

        assert_eq!(mem.read32(CCN_INTEVT_ADDRESS), 0x320);
        assert_eq!(mem.read32(0x1F00_0028), 0x320);
        assert_eq!(mem.read8(CCN_INTEVT_ADDRESS), 0x20);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn rte_does_not_acknowledge_holly_status() {
        let mut mem = Memory::new();
        mem.iml6nrm = 1 << 3;
        mem.raise_ist(1 << 3);
        mem.irq_active = Some(3);

        mem.on_rte();

        assert_eq!(mem.irq_active, None);
        assert_eq!(mem.istnrm & (1 << 3), 1 << 3);
        assert_eq!(mem.irq_level, 6);

        mem.clear_ist(1 << 3);
        assert_eq!(mem.irq_level, 0);
    }

    #[test]
    fn tmu_counts_down_respects_tstr_prescaler_and_underflow() {
        let mut mem = Memory::new();
        // Stopped channel (TSTR == 0) must not count.
        mem.write32(0xFFD8_000C, 0xFFFF_FFFF);
        mem.tick_video(64);
        assert_eq!(mem.read32(0xFFD8_000C), 0xFFFF_FFFF);

        // Start TMU0 with TCR0=0 (shift 4 = divide by 16).
        mem.write16(0xFFD8_0010, 0);
        mem.write8(0xFFD8_0004, 1);
        let t0 = 0xFFFF_FFFFu32.wrapping_sub(mem.read32(0xFFD8_000C));
        mem.tick_video(64);
        assert_eq!(mem.read32(0xFFD8_000C), 0xFFFF_FFFF - 4);
        let t1 = 0xFFFF_FFFFu32.wrapping_sub(mem.read32(0xFFD8_000C));
        assert!(t1 > t0);

        // Prescaler mode 2 (shift 8 = divide by 256).
        mem.write32(0xFFD8_0018, 100);
        mem.write16(0xFFD8_001C, 2);
        mem.write8(0xFFD8_0004, 0x02);
        mem.tick_video(512);
        assert_eq!(mem.read32(0xFFD8_0018), 98);

        // Underflow reloads from TCOR0 and sets UNF (bit 8) in TCR0.
        mem.write32(0xFFD8_0008, 9);
        mem.write32(0xFFD8_000C, 1);
        mem.write16(0xFFD8_0010, 0);
        mem.write8(0xFFD8_0004, 0x01);
        mem.tick_video(32); // 2 ticks: 1 -> 0 -> 9
        assert_eq!(mem.read32(0xFFD8_000C), 9);
        assert_eq!(mem.read16(0xFFD8_0010) & 0x0100, 0x0100);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn pvr2_yuv420_converter_writes_yuv422_and_raises_irq_bit6() {
        let mut mem = Memory::new();
        // 1x1 macroblock (16x16 texture) at VRAM offset 0x0010_0000.
        mem.write32(0xA05F_814C, 0);
        mem.write32(0xA05F_8148, 0x0010_0000);
        assert_eq!(mem.read32(0xA05F_8150), 0);
        assert_eq!(mem.unmapped_total, 0);

        // Build one 384-byte YUV420 macroblock: U=0x20, V=0xE0, Y=0x80..
        let mut block = [0u8; 384];
        block[0..64].fill(0x20);
        block[64..128].fill(0xE0);
        for i in 0..256 {
            block[128 + i] = i as u8;
        }
        // CH2 DMA route to 0x1080_0000.
        let src = 0xACC2_0000u32;
        let src_off = (src & 0x00FF_FFFF) as usize;
        mem.ram[src_off..src_off + 384].copy_from_slice(&block);
        mem.write32(DMAC_DMAOR, 0x8201);
        mem.write32(DMAC_SAR2, src);
        mem.write32(SB_C2DSTAT, 0x1080_0000);
        mem.write32(SB_C2DLEN, 384);
        mem.write32(SB_C2DST, 1);

        assert_eq!(mem.ta_yuv_dma_count, 1);
        assert_eq!(mem.read32(0xA05F_8150), 1);
        assert_eq!(mem.istnrm & (1 << 6), 1 << 6);
        assert_eq!(mem.istnrm & (1 << 19), 1 << 19);
        // Top-left pair in YUV422: [U, Y00, V, Y01], row 1: [U, Y10, V, Y11].
        assert_eq!(&mem.vram[0x10_0000..0x10_0004], &[0x20, 0x00, 0xE0, 0x01]);
        assert_eq!(&mem.vram[0x10_0020..0x10_0024], &[0x20, 0x08, 0xE0, 0x09]);

        // Also verify Store Queue PREF route (area=4, sub=0x0080_0000).
        mem.clear_ist(1 << 6);
        mem.write32(0xFF00_0038, 0x10);
        for pkt in 0..12 {
            for w in 0..8u32 {
                let off = pkt * 32 + (w as usize) * 4;
                let word = u32::from_le_bytes(block[off..off + 4].try_into().unwrap());
                mem.write32(0xE080_0000 + w * 4, word);
            }
            mem.pref(0xE080_0000);
        }
        assert_eq!(mem.read32(0xA05F_8150), 1);
        assert_eq!(mem.istnrm & (1 << 6), 1 << 6);
        assert_eq!(&mem.vram[0x10_0000..0x10_0004], &[0x20, 0x00, 0xE0, 0x01]);
    }

    #[test]
    fn maple_dma_raises_holly_istnrm_bit12() {
        let mut mem = Memory::new();
        let table = 0x8C00_1000u32;
        let reply = 0x8C00_1100u32;
        // Single last command (op=0, plen=1, get-condition=9 for port A).
        mem.write32(table, 0x8000_0000);
        mem.write32(table + 4, reply);
        mem.write32(table + 8, 0x0000_2009);
        mem.write32(0xA05F_6920, 1 << 12); // IML4NRM
        mem.write32(0xA05F_6C04, table & 0x1FFF_FFE0);
        mem.write32(0xA05F_6C14, 1); // enable
        mem.write32(0xA05F_6C18, 1); // start DMA

        assert_eq!(mem.read32(0xA05F_6900) & (1 << 12), 1 << 12);
        assert_eq!((mem.irq_level, mem.irq_bit), (4, 12));
        // Port A controller reply header advertises VMU subdevice in slot 1 (0x21).
        let hdr = mem.read32(reply);
        assert_eq!(hdr & 0xFF, 0x08);
        assert_eq!((hdr >> 16) & 0xFF, 0x21);
    }

    #[test]
    fn maple_dma_routes_vmu_slot_a1_and_returns_ffffffff_for_empty_ports() {
        let mut mem = Memory::new();
        let table = 0x8C00_2000u32;
        let reply_vmu = 0x8C00_2400u32;
        let reply_empty = 0x8C00_2800u32;

        // Transfer 1: bus 0, reci=0x01 (VMU A1), cmd=0x0A (GetMediaInfo), func=MFID_1_STORAGE.
        mem.write32(table, 0x0000_0002); // op=0, bus=0, plen=3 words, not last
        mem.write32(table + 4, reply_vmu);
        mem.write32(table + 8, 0x0200_010A); // cmd=0x0A, reci=0x01, sender=0x00, words=2
        mem.write32(table + 12, 0x0200_0000); // MFID_1_Storage
        mem.write32(table + 16, 0x0000_0000); // partition 0

        // Transfer 2: bus 1 (Port B, empty), reci=0x60, cmd=0x01 (DeviceRequest), last.
        let t2 = table + 20;
        mem.write32(t2, 0x8001_0000); // last=1, bus=1, op=0, plen=1
        mem.write32(t2 + 4, reply_empty);
        mem.write32(t2 + 8, 0x0040_6001);

        mem.write32(0xA05F_6C04, table & 0x1FFF_FFE0);
        mem.write32(0xA05F_6C14, 1);
        mem.write32(0xA05F_6C18, 1);

        let vmu_hdr = mem.read32(reply_vmu);
        assert_eq!(vmu_hdr & 0xFF, 0x08); // MDRS_DataTransfer
        assert_eq!((vmu_hdr >> 16) & 0xFF, 0x01); // VMU A1 origin
        assert_eq!(mem.read32(reply_vmu + 4), 0x0200_0000); // MFID_1_Storage
        assert_eq!(mem.read32(reply_vmu + 8) & 0xFFFF, 255); // total_size = 255
        assert_eq!(mem.read32(reply_empty), 0xFFFF_FFFF);
    }

    #[test]
    fn aica_irq_tracks_istext_bit1_not_istnrm_bit9() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_6924, 1 << 1); // IML4EXT
        mem.write32(0xA070_28B4, 1 << 10); // MCIEB sample interrupt
        mem.tick_aica_sample();

        assert_ne!(mem.istext & (1 << 1), 0);
        assert_eq!(mem.istnrm & (1 << 9), 0);
        assert_ne!(mem.read32(0xA05F_6900) & 0x4000_0000, 0);
        assert_eq!(mem.irq_level, 4);

        // Acknowledge via MCIRE clears SB_ISTEXT bit 1.
        mem.write32(0xA070_28BC, 1 << 10);
        assert_eq!(mem.istext & (1 << 1), 0);
        assert_eq!(mem.irq_level, 0);
    }

    #[test]
    fn channel2_start_transfers_ram_packets_to_ta_and_completes_dma() {
        let mut mem = Memory::new();
        let source = 0xACC1_7EA0;
        let source_offset = (source & 0x00FF_FFFF) as usize;
        for index in 0..64 {
            mem.ram[source_offset + index] = index as u8;
        }
        mem.regs.insert(DMAC_SAR2, source);
        mem.regs.insert(DMAC_DMAOR, 0x8201);
        mem.regs.insert(DMAC_CHCR2, 0);

        mem.write32(SB_C2DSTAT, 0x1000_0000);
        mem.write32(SB_C2DLEN, 0x40);
        mem.write32(SB_C2DST, 1);

        assert_eq!(mem.ta_dma_count, 1);
        assert_eq!(mem.ta_fifo.len(), 2);
        assert_eq!(mem.ta_fifo[0].0, 0);
        assert_eq!(mem.ta_fifo[0].1, std::array::from_fn(|i| i as u8));
        assert_eq!(mem.ta_fifo[1].1, std::array::from_fn(|i| (i + 32) as u8));
        assert_eq!(mem.register_value(DMAC_SAR2), 0x0CC1_7EE0);
        assert_eq!(mem.register_value(DMAC_DMATCR2), 0);
        assert_eq!(mem.register_value(DMAC_CHCR2) & 0x2, 0x2);
        assert_eq!(mem.register_value(SB_C2DST), 0);
        assert_eq!(mem.register_value(SB_C2DLEN), 0);
        assert_eq!(mem.istnrm & (1 << 19), 1 << 19);
    }

    fn submit_ta_fixture(mem: &mut Memory, packets: &[[u32; 8]]) {
        let source = 0xACC1_7EA0;
        let mut offset = (source & 0x00FF_FFFF) as usize;
        for packet in packets {
            for word in packet {
                mem.ram[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
                offset += 4;
            }
        }
        mem.write32(DMAC_SAR2, source);
        mem.write32(DMAC_DMAOR, 0x8201);
        mem.write32(SB_C2DSTAT, 0x1000_0000);
        mem.write32(SB_C2DLEN, (32 * packets.len()) as u32);
        mem.write32(SB_C2DST, 1);
    }

    #[test]
    fn pal_ta_fixtures_signal_list_end_separately_from_channel2_completion() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        // Exact register-observed parameter headers, followed by a zero EOL packet.
        for (pcw, eol_bit) in [(0x8000_0000, 7), (0x8100_0000, 8), (0x8200_0000, 9)] {
            mem.write32(0xA05F_8144, 0x8000_0000);
            let eol = 1 << eol_bit;
            mem.write32(0xA05F_6930, eol);
            submit_ta_fixture(&mut mem, &[
                [pcw, 0, 0x0080_0400, 0, u32::MAX, u32::MAX, u32::MAX, u32::MAX],
                [0; 8],
            ]);
            assert_eq!(mem.read32(istnrm), ch2 | eol);
            assert_eq!((mem.irq_level, mem.irq_bit), (6, eol_bit));
            mem.write32(istnrm, eol);
            assert_eq!(mem.read32(istnrm), ch2);
            assert_eq!(mem.irq_level, 0);
            mem.write32(istnrm, ch2);
        }
    }

    #[test]
    fn ta_end_uses_active_header_across_dma_boundaries() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[[0x8200_0000; 8]]);
        assert_eq!(mem.read32(istnrm), ch2);
        mem.write32(istnrm, ch2);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2 | (1 << 9));
    }

    #[test]
    fn ta_modifier_vertex_tail_cannot_be_mistaken_for_end_of_list() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[
            [0x8100_0000; 8],
            [0xE000_0000; 8],
            [0; 8],
        ]);
        assert_eq!(mem.read32(istnrm), ch2);
        submit_ta_fixture(&mut mem, &[[0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2 | (1 << 8));
    }

    #[test]
    fn ta_unmodeled_vertex_format_does_not_invent_list_end() {
        let mut mem = Memory::new();
        let istnrm = 0xA05F_6900;
        let ch2 = 1 << 19;
        mem.write32(0xA05F_8144, 0x8000_0000);
        submit_ta_fixture(&mut mem, &[[0x8000_005C; 8], [0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2);
        mem.write32(0xA05F_8160, 0);
        submit_ta_fixture(&mut mem, &[[0x8000_0000; 8], [0; 8]]);
        assert_eq!(mem.read32(istnrm), ch2 | (1 << 7));
    }

    #[test]
    fn only_the_actual_start_render_register_is_classified_as_render_start() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_8044, 0x0080_0004);
        assert_eq!(mem.startrender_write, None);
        assert!(!mem.render_done_pending);

        mem.write32(0xA05F_8014, 0xFFFF_FFFF);
        assert_eq!(mem.startrender_write, Some(0xFFFF_FFFF));
        assert!(mem.render_done_pending);

        mem.tick_video(1);
        assert!(!mem.render_done_pending);
        assert_eq!(mem.istnrm & 0x7, 0x7);
    }

    #[test]
    fn pal_hblank_mode_zero_only_interrupts_at_the_selected_line() {
        let mut mem = Memory::new();
        // Value written by the verified PAL boot, comparator line 0.
        mem.write32(0xA05F_80C8, 0x0345_0000);
        mem.tick_video(0);
        let line = mem.video.steps_per_line;
        mem.tick_video(line);
        assert_eq!(mem.istnrm & (1 << 5), 0);
        mem.video.position = mem.video.steps_per_frame - 1;
        mem.tick_video(1);
        assert_eq!(mem.istnrm & (1 << 5), 1 << 5);
    }

    #[test]
    fn hblank_mode_two_and_vblank_can_interrupt_on_the_same_line() {
        let mut mem = Memory::new();
        mem.write32(0xA05F_80C8, 2 << 12);
        // Vertical blank-in on scanline 1.
        mem.write32(0xA05F_80CC, 0x0015_0001);
        mem.tick_video(0);
        let line = mem.video.steps_per_line;
        mem.tick_video(line);
        assert_eq!(mem.istnrm & 0x28, 0x28);
    }

    #[test]
    fn polling_spg_status_advances_the_video_clock_by_one_line() {
        let mut mem = Memory::new();
        for _ in 0..100 {
            mem.tick_video(1);
        }
        let prima = mem.read32(0xA05F_810C) & 0x3ff;
        let dopo = mem.read32(0xA05F_810C) & 0x3ff;
        // Due letture ravvicinate: il clock video avanza di una riga sola.
        assert_eq!(dopo, (prima + 1) % 262);
    }

    #[test]
    fn g2_dma_copies_ram_to_aica_and_raises_per_channel_irq() {
        let mut mem = Memory::new();
        let src = 0x0C00_1000u32;
        let dst = 0x0080_2000u32;
        let payload = [0x11u8, 0x22, 0x33, 0x44, 0xAA, 0xBB, 0xCC, 0xDD];
        mem.ram[0x1000..0x1000 + payload.len()].copy_from_slice(&payload);

        // Channel 0 (AICA): STAG=dst, STAR=src, LEN=8, DIR=0, EN=1, ST=1
        mem.write32(0xA05F_7800, dst);
        mem.write32(0xA05F_7804, src);
        mem.write32(0xA05F_7808, payload.len() as u32);
        mem.write32(0xA05F_780C, 0);
        mem.write32(0xA05F_7814, 1);
        mem.write32(0xA05F_7818, 1);

        assert_eq!(&mem.aica[0x2000..0x2000 + payload.len()], &payload);
        assert_eq!(mem.g2.channels[0].st, 0);
        assert_eq!(mem.g2.channels[0].len, 0);
        assert_eq!(mem.g2.channels[0].susp & crate::dc::g2::SUSP_DONE, crate::dc::g2::SUSP_DONE);
        assert_eq!(mem.istnrm & (1 << 15), 1 << 15);
        assert_eq!(mem.istnrm & (1 << 16), 0);

        // Channel 1 (Ext1): raises bit 16
        mem.write32(0xA05F_7820, 0x0500_0100);
        mem.write32(0xA05F_7824, src);
        mem.write32(0xA05F_7828, payload.len() as u32);
        mem.write32(0xA05F_782C, 0);
        mem.write32(0xA05F_7834, 1);
        mem.write32(0xA05F_7838, 1);

        let got: Vec<u8> = (0..payload.len() as u32)
            .map(|i| mem.read8(0x0500_0100 + i))
            .collect();
        assert_eq!(got, payload);
        assert_eq!(mem.istnrm & (1 << 16), 1 << 16);
    }

    #[test]
    fn address_below_g2_base_does_not_underflow() {
        let mut mem = Memory::new();
        assert_eq!(mem.read8(0x0000_0000), 0);
        mem.write8(0x0000_0000, 0);
    }

    #[test]
    fn channel2_texture_dma_copies_ram_to_vram_and_raises_ch2_irq() {
        let mut mem = Memory::new();
        let src = 0xAC00_2000u32;
        let src_off = (src & 0x00FF_FFFF) as usize;
        for i in 0..64 {
            mem.ram[src_off + i] = (i as u8).wrapping_mul(3);
        }
        mem.write32(DMAC_DMAOR, 0x0000_8201);
        mem.write32(DMAC_SAR2, src);
        mem.write32(SB_C2DSTAT, 0x1152_C000);
        mem.write32(SB_C2DLEN, 64);
        mem.write32(SB_C2DST, 1);

        assert_eq!(mem.ta_tex_dma_count, 1);
        assert_eq!(mem.ta_tex_bytes, 64);
        assert_eq!(mem.register_value(SB_C2DST), 0);
        assert_eq!(mem.register_value(SB_C2DLEN), 0);
        assert_eq!(mem.istnrm & (1 << 19), 1 << 19);
        assert_eq!(&mem.vram[0x52_C000..0x52_C040], &mem.ram[src_off..src_off + 64]);
    }

    #[test]
    fn aica_rtc_reads_and_respects_write_enable() {
        let mut mem = Memory::new();
        assert_eq!(mem.read32(0xA071_0000), 0x5E5B);
        assert_eq!(mem.read32(0xA071_0004), 0x0000);
        // Write ignored while write-enable is 0.
        mem.write32(0xA071_0000, 0x1234);
        mem.write32(0xA071_0004, 0x5678);
        assert_eq!(mem.rtc_secs, 0x5E5B_0000);
        // Enable writes and update both halves.
        mem.write32(0xA071_0008, 1);
        mem.write32(0xA071_0000, 0x1234);
        mem.write32(0xA071_0004, 0x5678);
        assert_eq!(mem.read32(0xA071_0000), 0x1234);
        assert_eq!(mem.read32(0xA071_0004), 0x5678);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn oc_address_array_access_is_noop_without_unmapped_noise() {
        let mut mem = Memory::new();
        mem.write32(0xF400_0000, 0xDEAD_BEEF);
        mem.write32(0xF400_3FFC, 0xCAFE_BABE);
        assert_eq!(mem.read32(0xF400_0000), 0);
        assert_eq!(mem.read32(0xF400_3FFC), 0);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn maple_reply_encodes_buttons_active_low() {
        let mut mem = Memory::new();
        let (code, payload) = mem.maple_reply(9, 0x20);
        assert_eq!(code, 0x08);
        assert_eq!(u16::from_le_bytes([payload[4], payload[5]]), 0xFFFF);

        mem.pad.buttons = 0x08; // START
        let (_, payload_start) = mem.maple_reply(9, 0x20);
        assert_eq!(u16::from_le_bytes([payload_start[4], payload_start[5]]), 0xFFF7);

        // Verify all mapped Dreamcast controller bits (flycast gamepad.h) encode active-low.
        for bit in [0x0002u16, 0x0004, 0x0008, 0x0010, 0x0020, 0x0040, 0x0080, 0x0200, 0x0400] {
            mem.pad.buttons = bit;
            let (_, payload_btn) = mem.maple_reply(9, 0x20);
            assert_eq!(u16::from_le_bytes([payload_btn[4], payload_btn[5]]), (!bit) | 0xF901);
        }
    }

    #[test]
    fn vram_64bit_window_writes_into_vram_without_unmapped_noise() {
        let mut mem = Memory::new();
        mem.write32(0xA459_F000, 0x1234_5678);
        assert_eq!(
            u32::from_le_bytes([
                mem.vram[0x59_F000],
                mem.vram[0x59_F001],
                mem.vram[0x59_F002],
                mem.vram[0x59_F003],
            ]),
            0x1234_5678
        );
        assert_eq!(mem.read32(0xA459_F000), 0x1234_5678);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn vram32_offset_separates_64bit_and_32bit_views_and_preserves_words() {
        use super::vram32_offset;
        let mut mem = Memory::new();
        // Texture at 64-bit 0xA460_0000 must not collide with framebuffer at 32-bit 0xA560_0000.
        mem.write32(0xA460_0000, 0xAAAA_BBBB);
        mem.write32(0xA560_0000, 0x1122_3344);
        assert_eq!(mem.read32(0xA460_0000), 0xAAAA_BBBB);
        assert_eq!(mem.read32(0xA560_0000), 0x1122_3344);
        assert_eq!(vram32_offset(0x0020_0000), 0x0040_0000);
        assert_eq!(vram32_offset(0x0060_0000), 0x0040_0004);
        assert_eq!(vram32_offset(0x0020_0004), 0x0040_0008);
        assert_eq!(vram32_offset(0x0020_0001), 0x0040_0001);
        assert_eq!(mem.unmapped_total, 0);
    }

    #[test]
    fn area0_does_not_hijack_store_queue_addresses_into_aica() {
        let mut mem = Memory::new();
        mem.write32(0xE0F7_B2C0, 0xCAFE_BABE);
        assert_eq!(mem.read32(0xE0F7_B2C0), 0xCAFE_BABE);
        assert!(mem.aica.iter().all(|&b| b == 0));
    }

