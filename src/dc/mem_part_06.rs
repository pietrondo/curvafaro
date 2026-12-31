impl Memory {
    #[cold]
    #[inline(never)]
    fn write32_slow(&mut self, a: u32, v: u32) {
        if Self::is_oc_address_array(a) {
            return;
        }
        if Self::is_store_queue(a) {
            let o = (a & 0x3C) as usize;
            self.sq[o..o + 4].copy_from_slice(&v.to_le_bytes());
            return;
        }
        if self.qacr_write(a, v) {
            return;
        }
        if let Some(o) = Self::vram_offset(a) {
            self.vram[o..o + 4].copy_from_slice(&v.to_le_bytes());
            self.mark_vram_range_dirty(o, 4);
            return;
        }
        if let Some(o) = Self::aica_reg_offset(a) {
            self.aica_write(o as u32, 4, v);
            self.note_hw(a, true, v);
            return;
        }
        if let Some(o) = Self::aica_offset(a) {
            self.aica[o..o + 4].copy_from_slice(&v.to_le_bytes());
            self.note_hw(a, true, v);
            return;
        }
        if let Some(off) = Self::g2_offset(a) {
            self.g2.write(off, 4, v);
            self.note_hw(a, true, v);
            self.g2_run();
            return;
        }
        let phys = a & 0x1FFF_FFFF;
        if self.tmu_write(phys, v) {
            self.note_hw(a, true, v);
            return;
        }
        if self.rtc_write(phys, v) {
            self.note_hw(a, true, v);
            return;
        }
        if crate::dc::gdrom_ata::Ata::owns(phys) {
            self.ata.write32(phys, v);
            self.note_hw(a, true, v);
            return;
        }
        if self.dma_setup_trace_remaining != 0
            && self.ta_dma_count >= 3
            && (matches!(a, DMAC_SAR2 | DMAC_DMATCR2 | DMAC_CHCR2 | DMAC_DMAOR)
                || matches!(phys, 0x005F_6800 | 0x005F_6804 | 0x005F_6808))
        {
            eprintln!("C2 setup pc={:08x} addr={a:08x} value={v:08x}", self.pc);
            self.dma_setup_trace_remaining -= 1;
        }
        // TA_LIST_INIT and TA_LIST_CONT start a fresh registration context.
        // SOFTRESET clears it without acknowledging pending Holly interrupts.
        match phys {
            0x005F_8144 if v & 0x8000_0000 != 0 => {
                self.ta_state = TaState::Active { list: None, vertex_64: false, skip_next: false };
                let isp_base = self.pvr_reg(0x005F_8128) & 0x00FF_FFFC;
                self.ta_current_isp_base = isp_base;
                self.ta_streams.entry(isp_base).or_default().clear();
            }
            0x005F_8160 => {
                self.ta_state = TaState::Active { list: None, vertex_64: false, skip_next: false };
            }
            0x005F_8008 if v & 1 != 0 => self.ta_state = TaState::Disabled,
            _ => {}
        }
        if phys == 0x005F_8014 {
            if self.dma_trace { eprintln!("STARTRENDER pc={:08x} value={v:08x}", self.pc); }
            self.startrender_write = Some(v);
            let param_base = self.pvr_reg(0x005F_8020) & 0x00FF_FFFC;
            let packets = self
                .ta_streams
                .get(&param_base)
                .cloned()
                .or_else(|| (self.ta_streams.len() == 1).then(|| self.ta_streams.values().next().cloned()).flatten())
                .unwrap_or_default();
            self.last_render_packets.clone_from(&packets);
            if self.gpu_scene_only {
                let scene_id = self.render_count + 1;
                let scene = crate::dc::pvr2_ta::extract_scene(self, &packets, scene_id);
                self.last_render_stats = scene.stats;
                self.last_ta_scene = Some(scene);
            } else {
                let stats = crate::dc::pvr2_ta::render_frame(self, &packets);
                self.last_render_stats = stats;
            }
            self.render_count += 1;
            // Writing STARTRENDER schedules Holly normal bits 0, 1, 2
            // (RENDER_DONE_vd | RENDER_DONE_isp | RENDER_DONE), matching
            // Flycast (core/hw/pvr/pvr_regs.cpp, spg.cpp, holly_intc.h) and
            // phobos665/dream-recomp (docs/runtime-pvr.md).
            self.render_done_pending = true;
        }
        if self.ccn_write(a, v, u32::MAX, 0) {
            return;
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 {
            self.note_holly(a, true, v);
        }
        if self.holly_int_write(phys, v) {
            self.note_hw(a, true, v);
            return;
        }
        if matches!(phys, 0x005F_8148 | 0x005F_814C) {
            self.note_holly(a, true, v);
            self.note_hw(a, true, v);
            self.regs.insert(a, v);
            if self.pvr_writes.len() < 200 {
                self.pvr_writes.push((a, v));
            }
            if phys == 0x005F_8148 {
                self.yuv_tex_base = v;
                self.yuv_init();
            } else {
                self.yuv_tex_ctrl = v;
                if self.yuv_tex_cnt == 0 && self.yuv_index == 0 {
                    self.yuv_init();
                }
            }
            return;
        }
        self.note_access(a, true, v);
        self.regs.insert(a, v);
        if (0x005F_9000..0x005F_A000).contains(&phys) {
            self.pal_gen = self.pal_gen.wrapping_add(1);
        }
        if phys & 0x1FFF_0000 == 0x005F_0000 && self.pvr_writes.len() < 200 {
            self.pvr_writes.push((a, v));
        }
        self.note_spg_write(a);
        if phys == 0x005F_6808 {
            if v & 1 != 0 {
                self.start_ta_dma_ch2();
            } else if self.dma_trace {
                eprintln!("C2 non-start pc={:08x} value={v:08x}", self.pc);
            }
        }
        self.maple_write(a);
    }
}
#[cfg(test)]
mod tests {
    include!("mem_inner_01.rs");
    include!("mem_inner_02.rs");
}
