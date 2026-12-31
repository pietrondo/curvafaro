impl Memory {
    pub fn new() -> Memory {
        Memory {
            ram: vec![0; RAM_SIZE],
            vram: vec![0; VRAM_SIZE],
            aica: vec![0; AICA_SIZE],
            aica_regs: crate::dc::aica::Aica::new(),
            g2: crate::dc::g2::G2::new(),
            arm_reset_pending: false,
            arm_hold_pending: false,
            aica_irq_count: 0,
            arm_starts: 0,
            regs: HashMap::new(),
            arm7_reads: HashMap::new(),
            arm7_writes: HashMap::new(),
            ata: crate::dc::gdrom_ata::Ata::new(),
            unmapped: HashMap::new(),
            unmapped_total: 0,
            unmapped_log: Vec::new(),
            video: Video::new(),
            holly_log: Vec::new(),
            holly_stats: std::collections::BTreeMap::new(),
            pad: Pad::new(),
            vmu: crate::dc::vmu::Vmu::new(),
            maple_log: Vec::new(),
            maple_dma_count: 0,
            pc: 0,
            hw_stats: std::collections::BTreeMap::new(),
            hw_trace: false,
            istnrm: 0,
            istext: 0,
            isterr: 0,
            iml6nrm: 0,
            iml6ext: 0,
            iml6err: 0,
            iml4nrm: 0,
            iml4ext: 0,
            iml4err: 0,
            iml2nrm: 0,
            iml2ext: 0,
            iml2err: 0,
            irq_level: 0,
            irq_bit: 0,
            irq_active: None,
            irq_count: 0,
            irq_log: Vec::new(),
            tmu_tocr: 0,
            tmu_tstr: 0,
            tmu_tcor: [0xFFFF_FFFF; 3],
            tmu_tcnt: [0xFFFF_FFFF; 3],
            tmu_tcr: [0; 3],
            tmu_frac: [0; 3],
            yuv_unsupported_packets: 0,
            yuv_tex_base: 0,
            yuv_tex_ctrl: 0,
            yuv_tex_cnt: 0,
            yuv_dest: 0,
            yuv_blockcount: 0,
            yuv_x_curr: 0,
            yuv_y_curr: 0,
            yuv_x_size: 0,
            yuv_y_size: 0,
            yuv_buf: [0; 512],
            yuv_index: 0,
            ta_yuv_dma_count: 0,
            instr_count: 0,
            spg_poll_instr: [u64::MAX; 3],
            istnrm_cleared: 0,
            spg_revision: 0,
            startrender_write: None,
            render_done_pending: false,
            ta_fifo: Vec::new(),
            ta_streams: std::collections::BTreeMap::new(),
            last_render_packets: Vec::new(),
            ta_current_isp_base: 0,
            sq: [0; 64],
            qacr0: 0,
            qacr1: 0,
            sq_flush_count: 0,
            render_count: 0,
            last_render_stats: crate::dc::pvr2_ta::RenderStats::default(),
            gpu_scene_only: false,
            last_ta_scene: None,
            vram_gen: 1,
            vram_page_gen: [1; 256],
            pal_gen: 1,
            decoded_tex_cache: std::collections::HashMap::new(),
            pvr_writes: Vec::new(),
            stat_video_iters: 0,
            stat_maple_iters: 0,
            stat_ta_pkgs: 0,
            stat_hw_reads: 0,
            stat_hw_writes: 0,
            ta_state: TaState::Disabled,
            ta_dma_count: 0,
            ta_tex_dma_count: 0,
            ta_tex_bytes: 0,
            rtc_secs: 0x5E5B_0000,
            rtc_write_enable: 0,
            dma_trace: std::env::var_os("SEGAGT_DMA_TRACE").is_some(),
            dma_setup_trace_remaining: if std::env::var_os("SEGAGT_DMA_SETUP_TRACE").is_some() { 128 } else { 0 },
        }
    }

    /// Stamps one 32 KB VRAM page as modified for GPU texture-cache invalidation.
    #[inline(always)]
    pub fn mark_vram_dirty(&mut self, offset: usize) {
        self.vram_gen = self.vram_gen.wrapping_add(1);
        self.vram_page_gen[(offset & (VRAM_SIZE - 1)) >> 15] = self.vram_gen;
    }

    /// Stamps all 32 KB VRAM pages intersecting `[start, start + len)` as modified.
    #[inline]
    pub fn mark_vram_range_dirty(&mut self, start: usize, len: usize) {
        if len == 0 {
            return;
        }
        self.vram_gen = self.vram_gen.wrapping_add(1);
        let gen = self.vram_gen;
        if len >= VRAM_SIZE {
            self.vram_page_gen.fill(gen);
            return;
        }
        let mut pos = start & (VRAM_SIZE - 1);
        let mut rem = len;
        while rem > 0 {
            self.vram_page_gen[(pos & (VRAM_SIZE - 1)) >> 15] = gen;
            let step = (32_768 - (pos & 32_767)).min(rem);
            pos = pos.wrapping_add(step);
            rem -= step;
        }
    }

    /// Returns the maximum VRAM generation across all 32 KB pages intersecting `[start, start + len)`.
    #[inline]
    pub fn vram_max_gen(&self, start: u32, len: usize) -> u64 {
        let len = len.max(1);
        if len >= VRAM_SIZE {
            return self.vram_gen;
        }
        let mut pos = (start as usize) & (VRAM_SIZE - 1);
        let mut rem = len;
        let mut max_gen = 0u64;
        while rem > 0 {
            let g = self.vram_page_gen[(pos & (VRAM_SIZE - 1)) >> 15];
            if g > max_gen {
                max_gen = g;
            }
            let step = (32_768 - (pos & 32_767)).min(rem);
            pos = pos.wrapping_add(step);
            rem -= step;
        }
        max_gen
    }

    /// Ricalcola il livello di interrupt pronto per la CPU: il bit più basso
    /// fra quelli in attesa e non mascherati, con la priorità della console
    /// (IML6 = IRL9 vale 6, IML4 = IRL11 vale 4, IML2 = IRL13 vale 2).
    fn recalc_irq(&mut self) {
        let nrm = self.istnrm;
        let ext = self.istext;
        let (lvl, bit) = if (nrm & self.iml6nrm) != 0 {
            (6u8, (nrm & self.iml6nrm).trailing_zeros() as u8)
        } else if (ext & self.iml6ext) != 0 {
            (6u8, 32 + (ext & self.iml6ext).trailing_zeros() as u8)
        } else if (nrm & self.iml4nrm) != 0 {
            (4u8, (nrm & self.iml4nrm).trailing_zeros() as u8)
        } else if (ext & self.iml4ext) != 0 {
            (4u8, 32 + (ext & self.iml4ext).trailing_zeros() as u8)
        } else if (nrm & self.iml2nrm) != 0 {
            (2u8, (nrm & self.iml2nrm).trailing_zeros() as u8)
        } else if (ext & self.iml2ext) != 0 {
            (2u8, 32 + (ext & self.iml2ext).trailing_zeros() as u8)
        } else {
            (0u8, 0u8)
        };
        self.irq_level = lvl;
        self.irq_bit = bit;
    }

    /// Alza uno o più bit di SB_ISTNRM (come l'hardware Holly).
    pub fn raise_ist(&mut self, bits: u32) {
        self.istnrm |= bits;
        self.recalc_irq();
    }

    pub fn diag_hw_summary(&self) -> String {
        format!(
            "TMU tstr=0x{:02x} tcnt0=0x{:08x} tcr0=0x{:04x} | TA state={:?} isp_base=0x{:08x} | Holly istnrm=0x{:08x} iml6=0x{:08x} iml4=0x{:08x} iml2=0x{:08x} active={:?} | C2 tex_dma={} bytes={}",
            self.tmu_tstr,
            self.tmu_tcnt[0],
            self.tmu_tcr[0],
            self.ta_state,
            self.ta_current_isp_base,
            self.istnrm,
            self.iml6nrm,
            self.iml4nrm,
            self.iml2nrm,
            self.irq_active,
            self.ta_tex_dma_count,
            self.ta_tex_bytes,
        )
    }

    /// Cancella i bit scritti in SB_ISTNRM (scrivere 1 cancella).
    pub fn clear_ist(&mut self, bits: u32) {
        self.istnrm &= !bits;
        self.recalc_irq();
    }

    /// Indirizzo del gestore installato dal gioco per un bit di SB_ISTNRM.
    /// La BIOS tiene la tabella dei gestori a 0x8C000200 (un puntatore per bit).
    pub fn irq_handler(&self, bit: u8) -> u32 {
        let at = 0x200 + (bit as usize) * 4;
        if at + 4 <= self.ram.len() {
            u32::from_le_bytes([self.ram[at], self.ram[at + 1], self.ram[at + 2], self.ram[at + 3]])
        } else {
            0
        }
    }

    /// Ritorno da interrupt: cancella il bit che era stato consegnato.
    pub fn on_rte(&mut self) {
        // RTE restores CPU state; Holly interrupt status is cleared only by a
        // device event or an explicit write-one-to-clear to SB_ISTNRM.
        self.irq_active = None;
    }

    /// Avanza il tempo video; a ogni evento alza il bit corrispondente di
    /// SB_ISTNRM, come fa Holly, e a ogni nuovo frame esegue il Maple DMA
    /// sincronizzato col vertical blank.
    #[inline(always)]
    pub fn tick_video(&mut self, steps: u64) {
        self.instr_count = self.instr_count.wrapping_add(steps);
        let next_pos = self.video.position + steps;
        if (self.tmu_tstr & 7) == 0
            && !self.render_done_pending
            && self.spg_revision == self.video.spg_revision
            && next_pos < self.video.next_line_at
        {
            self.video.position = next_pos;
            return;
        }
        self.tick_video_clock_slow(steps);
    }

    /// Advances logical SH-4 time and video state for side-effect-free skipped instructions.
    pub fn advance_skipped_instructions(&mut self, steps: u64) {
        self.instr_count = self.instr_count.wrapping_add(steps);
        self.tick_video_clock(steps);
    }

    /// True while any SH-4 timer can underflow during a video-time fast-forward.
    #[inline(always)]
    pub fn any_tmu_running(&self) -> bool {
        self.tmu_tstr & 0x7 != 0
    }

    /// Avanza il clock video di una riga se il guest sta interrogando in
    /// polling il registro indicato: su hardware l'attesa brucia un frame
    /// intero di cicli, qui il clock avanza e il conteggio istruzioni no.
    fn poll_step(&mut self, idx: usize) {
        if self.instr_count.wrapping_sub(self.spg_poll_instr[idx]) < 32 {
            self.tick_video_clock(self.video.steps_per_line);
        }
        self.spg_poll_instr[idx] = self.instr_count;
    }

    /// Avanza il clock video e gli interrupt senza consumare un'istruzione:
    /// serve per i salti di attesa del guest, che su hardware bruciano tempo.
    pub fn tick_video_clock(&mut self, steps: u64) {
        self.tick_video_clock_slow(steps);
    }

    #[cold]
    #[inline(never)]
    fn tick_video_clock_slow(&mut self, steps: u64) {
        self.tick_tmu(steps);
        if self.render_done_pending {
            self.render_done_pending = false;
            self.raise_ist(0x7);
        }
        if self.spg_revision != self.video.spg_revision {
            let load = self.pvr_reg(0x005F_80D8);
            let vblank_int = self.pvr_reg(0x005F_80CC);
            let vblank = self.pvr_reg(0x005F_80DC);
            let control = self.pvr_reg(0x005F_80D0);
            self.video.configure(
                if load == 0 { 0x0106_0359 } else { load },
                if vblank_int == 0 { 0x0015_0104 } else { vblank_int },
                if vblank == 0 { 0x0015_0104 } else { vblank },
                control,
            );
            self.video.spg_hblank_int = self.pvr_reg(0x005F_80C8);
            self.video.spg_revision = self.spg_revision;
        }
        let events = self.video.tick(steps);
        self.stat_video_iters += self.video.iters;
        if events != 0 {
            self.raise_ist(events);
        }
        if events & VIDEO_VBLANK_IN != 0 {
            self.maple_vblank();
        }
    }

    pub fn pvr_reg(&self, phys: u32) -> u32 {
        let p4 = phys | 0xA000_0000;
        self.regs.get(&p4).or_else(|| self.regs.get(&phys)).copied().unwrap_or(0)
    }

    #[inline]
    fn register_value(&self, address: u32) -> u32 {
        let address = address & !3;
        let physical = address & 0x1FFF_FFFF;
        let p4 = physical | 0xA000_0000;
        self.regs
            .get(&address)
            .or_else(|| self.regs.get(&p4))
            .or_else(|| self.regs.get(&physical))
            .copied()
            .unwrap_or(0)
    }

    fn submit_ta_packet(&mut self, dst: u32, packet: [u8; 32]) {
        self.stat_ta_pkgs += 1;
        if self.ta_fifo.len() < 65_536 {
            self.ta_fifo.push((dst, packet));
        }
        self.ta_streams.entry(self.ta_current_isp_base).or_default().push(packet);
        self.accept_ta_packet(&packet);
    }

    fn accept_ta_packet(&mut self, packet: &[u8; 32]) {
        use TaState::*;
        let (active_list, vertex_64, skip_next) = match self.ta_state {
            Disabled | Unknown => return,
            Active { list, vertex_64, skip_next } => (list, vertex_64, skip_next),
        };
        if skip_next {
            self.ta_state = Active { list: active_list, vertex_64, skip_next: false };
            return;
        }
        let pcw = u32::from_le_bytes(packet[..4].try_into().unwrap());
        let parameter = pcw >> 29;
        let packet_list = ((pcw >> 24) & 7) as u8;
        match parameter {
            // Flycast ta.cpp:222-233: End-of-List always finishes the active list,
            // or the list named in PCW bits 26..24 when no list is active (empty list),
            // ignoring any stale Store Queue residue in bytes 4..32.
            0 => {
                let list = active_list.or(Some(packet_list));
                if let Some((list, &bit)) = list.and_then(|list| {
                    TA_LIST_END_BITS.get(list as usize).map(|bit| (list, bit))
                }) {
                    self.raise_ist(1 << bit);
                    if self.dma_trace {
                        eprintln!("TA EOL pc={:08x} list={list} irq_bit={bit} status={:08x}", self.pc, self.istnrm);
                    }
                }
                self.ta_state = Active { list: None, vertex_64: false, skip_next: false };
            }
            1 | 2 => {} // 32-byte tile-clip and object-list-set controls
            4 => {
                let list = active_list.unwrap_or(packet_list);
                if (list as usize) >= TA_LIST_END_BITS.len() {
                    self.ta_state = Unknown;
                    return;
                }
                if list == 1 || list == 3 {
                    self.ta_state = Active { list: Some(list), vertex_64: true, skip_next: false };
                    return;
                }
                let col = (pcw >> 4) & 3;
                let off = (pcw & 4) != 0;
                let tex = (pcw & 8) != 0;
                let vol = (pcw & 0x40) != 0;
                if vol && col == 1 {
                    self.ta_state = Unknown;
                    return;
                }
                let header_64 = (!vol && col == 2 && tex && off) || (vol && col == 2);
                let v64 = tex && ((!vol && col == 1) || vol);
                self.ta_state = Active { list: Some(list), vertex_64: v64, skip_next: header_64 };
            }
            5 => {
                let list = active_list.unwrap_or(packet_list);
                if list == 1 || list == 3 || list > 4 {
                    self.ta_state = Unknown;
                    return;
                }
                self.ta_state = Active { list: Some(list), vertex_64: true, skip_next: false };
            }
            7 => {
                if active_list.is_some() {
                    self.ta_state = Active { list: active_list, vertex_64, skip_next: vertex_64 };
                } else {
                    self.ta_state = Unknown;
                }
            }
            _ => self.ta_state = Unknown,
        }
    }

    /// Execute Holly's direct-list channel-2 DMA when SB_C2DST is started.
    /// TA data is retained as 32-byte packets for the PVR path to consume.
    fn start_ta_dma_ch2(&mut self) {
        let dmaor = self.register_value(DMAC_DMAOR);
        if self.dma_trace {
            eprintln!("C2 start pc={:08x} dmaor={dmaor:08x} sar2={:08x} dst={:08x} len={:08x}", self.pc, self.register_value(DMAC_SAR2), self.register_value(SB_C2DSTAT), self.register_value(SB_C2DLEN));
        }
        if dmaor & 0x0000_8201 != 0x0000_8201 {
            if self.dma_trace { eprintln!("C2 rejected: DMAOR"); }
            return;
        }

        let source = self.register_value(DMAC_SAR2) & 0x1FFF_FFE0;
        let destination_register = self.register_value(SB_C2DSTAT);
        let destination = destination_register & 0x01FF_FFE0;
        let length = self.register_value(SB_C2DLEN) as usize;

        // Channel 2 handles both the TA polygon FIFO (bit 24 clear) and
        // direct VRAM/texture uploads at 0x11000000-0x117FFFFF.
        if source >> 26 != 3 || length > RAM_SIZE {
            if self.dma_trace { eprintln!("C2 not handled: ram={} oversized={}", source >> 26 == 3, length > RAM_SIZE); }
            return;
        }

        let source_offset = (source & 0x00FF_FFFF) as usize;
        if (destination_register & 0x1F80_0000) == 0x1100_0000 {
            let vram_dst = (destination_register & 0x007F_FFE0) as usize;
            for i in 0..length {
                let b = self.ram[(source_offset + i) & (RAM_SIZE - 1)];
                self.vram[(vram_dst + i) & (VRAM_SIZE - 1)] = b;
            }
            self.mark_vram_range_dirty(vram_dst, length);
            self.ta_tex_dma_count += 1;
            self.ta_tex_bytes += length as u64;
            self.regs.insert(DMAC_SAR2, source.wrapping_add(length as u32));
            self.regs.insert(DMAC_DMATCR2, 0);
            let chcr = self.register_value(DMAC_CHCR2);
            self.regs.insert(DMAC_CHCR2, chcr | 0x2); // TE: transfer complete
            self.regs.insert(SB_C2DST, 0);
            self.regs.insert(SB_C2DLEN, 0);
            self.raise_ist(1 << 19); // Holly channel-2 DMA completion
            if self.dma_trace { eprintln!("C2 completed route=VRAM dst={vram_dst:06x} bytes={length} completion_status={:08x}", self.istnrm); }
            return;
        }

        if (destination_register & 0x1F80_0000) == 0x1080_0000 {
            for packet_index in 0..(length / 32) {
                let mut packet = [0; 32];
                let packet_offset = (source_offset + packet_index * 32) & (RAM_SIZE - 1);
                for (byte_index, byte) in packet.iter_mut().enumerate() {
                    *byte = self.ram[(packet_offset + byte_index) & (RAM_SIZE - 1)];
                }
                self.yuv_push_packet(&packet);
            }
            self.ta_yuv_dma_count += 1;
            self.regs.insert(DMAC_SAR2, source.wrapping_add(length as u32));
            self.regs.insert(DMAC_DMATCR2, 0);
            let chcr = self.register_value(DMAC_CHCR2);
            self.regs.insert(DMAC_CHCR2, chcr | 0x2); // TE: transfer complete
            self.regs.insert(SB_C2DST, 0);
            self.regs.insert(SB_C2DLEN, 0);
            self.raise_ist(1 << 19); // Holly channel-2 DMA completion
            if self.dma_trace { eprintln!("C2 completed route=YUV packets={} yuv_cnt={} unsupported_packets={} completion_status={:08x}", length / 32, self.yuv_tex_cnt, self.yuv_unsupported_packets, self.istnrm); }
            return;
        }

        if destination_register & 0x0100_0000 != 0 {
            if self.dma_trace { eprintln!("C2 not handled: texture=true dst={destination_register:08x}"); }
            return;
        }
        for packet_index in 0..(length / 32) {
            let mut packet = [0; 32];
            let packet_offset = (source_offset + packet_index * 32) & (RAM_SIZE - 1);
            for (byte_index, byte) in packet.iter_mut().enumerate() {
                *byte = self.ram[(packet_offset + byte_index) & (RAM_SIZE - 1)];
            }
            if self.dma_trace {
                let words: [u32; 8] = std::array::from_fn(|i| {
                    u32::from_le_bytes(packet[i * 4..i * 4 + 4].try_into().unwrap())
                });
                eprintln!("TA packet pc={:08x} index={} src={:08x} dst={destination:08x} words={words:08x?}", self.pc, packet_index, source.wrapping_add((packet_index * 32) as u32));
            }
            self.submit_ta_packet(destination, packet);
        }

        self.ta_dma_count += 1;
        self.regs.insert(DMAC_SAR2, source.wrapping_add(length as u32));
        self.regs.insert(DMAC_DMATCR2, 0);
        let chcr = self.register_value(DMAC_CHCR2);
        self.regs.insert(DMAC_CHCR2, chcr | 0x2); // TE: transfer complete
        self.regs.insert(SB_C2DST, 0);
        self.regs.insert(SB_C2DLEN, 0);
        self.raise_ist(1 << 19); // Holly channel-2 DMA completion
        if self.dma_trace { eprintln!("C2 completed route=TA packets={} completion_status={:08x}", length / 32, self.istnrm); }
    }

    fn note_spg_write(&mut self, addr: u32) {
        let phys = addr & 0x1FFF_FFFF;
        if (0x005F_80C8..=0x005F_80E0).contains(&phys) {
            self.spg_revision = self.spg_revision.wrapping_add(1);
        }
    }

    /// Legge un registro di stato/maschera degli interrupt Holly, se
    /// l'indirizzo è uno di quelli.
    fn holly_int_read(&mut self, phys: u32) -> Option<u32> {
        let v = match phys {
            0x005F_6900 => (self.istnrm & 0x3FFF_FFFF)
                | if self.istext != 0 { 0x4000_0000 } else { 0 }
                | if self.isterr != 0 { 0x8000_0000 } else { 0 },
            0x005F_6904 => self.istext,
            0x005F_6908 => self.isterr,
            0x005F_6910 => self.iml2nrm,
            0x005F_6914 => self.iml2ext,
            0x005F_6918 => self.iml2err,
            0x005F_6920 => self.iml4nrm,
            0x005F_6924 => self.iml4ext,
            0x005F_6928 => self.iml4err,
            0x005F_6930 => self.iml6nrm,
            0x005F_6934 => self.iml6ext,
            0x005F_6938 => self.iml6err,
            _ => return None,
        };
        Some(v)
    }

}
