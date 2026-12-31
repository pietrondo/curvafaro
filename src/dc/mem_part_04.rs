impl Memory {
    /// Lettura dal punto di vista dell'ARM7: sotto 0x00800000 c'e' la wave
    /// memory, da 0x00800000 in poi ci sono i registri AICA (Flycast,
    /// arm_mem.h).
    #[inline(always)]
    pub fn arm7_read8(&mut self, addr: u32) -> u8 {
        if self.hw_trace {
            self.note_arm7_read(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 1);
            self.aica[o]
        } else {
            self.aica_regs.read(a & 0x7FFF, 1) as u8
        }
    }

    #[inline(always)]
    pub fn arm7_read16(&mut self, addr: u32) -> u16 {
        if self.hw_trace {
            self.note_arm7_read(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 2);
            u16::from_le_bytes([self.aica[o], self.aica[o + 1]])
        } else {
            self.aica_regs.read(a & 0x7FFF, 2) as u16
        }
    }

    #[inline(always)]
    pub fn arm7_read32(&mut self, addr: u32) -> u32 {
        if self.hw_trace {
            self.note_arm7_read(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 4);
            let b = &self.aica[o..o + 4];
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            self.aica_regs.read(a & 0x7FFF, 4)
        }
    }

    #[inline(always)]
    pub fn arm7_write8(&mut self, addr: u32, value: u8) {
        if self.hw_trace {
            self.note_arm7_write(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 1);
            self.aica[o] = value;
        } else {
            self.aica_write(a & 0x7FFF, 1, value as u32);
        }
    }

    #[inline(always)]
    pub fn arm7_write16(&mut self, addr: u32, value: u16) {
        if self.hw_trace {
            self.note_arm7_write(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 2);
            self.aica[o..o + 2].copy_from_slice(&value.to_le_bytes());
        } else {
            self.aica_write(a & 0x7FFF, 2, value as u32);
        }
    }

    #[inline(always)]
    pub fn arm7_write32(&mut self, addr: u32, value: u32) {
        if self.hw_trace {
            self.note_arm7_write(addr);
        }
        let a = addr & 0x00FF_FFFF;
        if a < 0x0080_0000 {
            let o = self.aica_index(a, 4);
            self.aica[o..o + 4].copy_from_slice(&value.to_le_bytes());
        } else {
            self.aica_write(a & 0x7FFF, 4, value);
        }
    }

    /// Conta gli indirizzi letti dall'ARM7: dicono cosa aspetta il
    /// programma del suono (diagnostica, con la traccia hardware).
    #[inline]
    fn note_arm7_read(&mut self, addr: u32) {
        if !self.hw_trace {
            return;
        }
        if self.arm7_reads.len() < 4096 || self.arm7_reads.contains_key(&addr) {
            *self.arm7_reads.entry(addr).or_insert(0) += 1;
        }
    }

    /// Conta gli indirizzi scritti dall'ARM7.
    #[inline]
    fn note_arm7_write(&mut self, addr: u32) {
        if !self.hw_trace {
            return;
        }
        if self.arm7_writes.len() < 4096 || self.arm7_writes.contains_key(&addr) {
            *self.arm7_writes.entry(addr).or_insert(0) += 1;
        }
    }

    /// Resolve the P4 virtual address and its physical alias to one CCN slot.
    #[inline]
    fn ccn_key(addr: u32) -> Option<u32> {
        (((addr & !3) & 0x1FFF_FFFF) == CCN_INTEVT_PHYSICAL).then_some(CCN_INTEVT_PHYSICAL)
    }

    #[inline]
    fn ccn_read(&self, addr: u32) -> Option<u32> {
        let key = Self::ccn_key(addr)?;
        Some(self.regs.get(&key).copied().unwrap_or(0))
    }

    /// Store INTEVT through its one physical register slot, applying the SH-4
    /// register mask used by the CCN mapping.
    #[inline]
    fn ccn_write(&mut self, addr: u32, value: u32, mask: u32, shift: u32) -> bool {
        let Some(key) = Self::ccn_key(addr) else {
            return false;
        };
        let current = self.regs.get(&key).copied().unwrap_or(0);
        let shifted_mask = mask << shift;
        let next = (current & !shifted_mask) | ((value << shift) & shifted_mask);
        self.regs.insert(key, next & CCN_INTEVT_MASK);
        true
    }

    /// The bus-backed value used for CPU status and guest-visible P4 reads.
    pub fn ccn_intevt(&self) -> u32 {
        self.regs.get(&CCN_INTEVT_PHYSICAL).copied().unwrap_or(0)
    }

    #[inline]
    fn is_oc_address_array(addr: u32) -> bool {
        (0xF400_0000..=0xF400_3FFF).contains(&addr)
    }

    #[inline]
    fn is_store_queue(addr: u32) -> bool {
        (0xE000_0000..=0xE3FF_FFFF).contains(&addr)
    }

    #[inline]
    fn qacr_read(&self, addr: u32) -> Option<u32> {
        match addr & 0x1FFF_FFFC {
            0x1F00_0038 => Some(self.qacr0),
            0x1F00_003C => Some(self.qacr1),
            _ => None,
        }
    }

    #[inline]
    fn qacr_write(&mut self, addr: u32, value: u32) -> bool {
        match addr & 0x1FFF_FFFC {
            0x1F00_0038 => {
                self.qacr0 = value & 0x1C;
                true
            }
            0x1F00_003C => {
                self.qacr1 = value & 0x1C;
                true
            }
            _ => false,
        }
    }

    /// Flush one 32-byte SH-4 Store Queue burst on `PREF @Rn`.
    /// Derived from flyinghead/flycast (`core/hw/sh4/storeq.cpp`, `ccn.cpp`, GPL-2.0).
    pub fn pref(&mut self, addr: u32) {
        if (addr & 0xFC00_0000) != 0xE000_0000 {
            return;
        }
        let idx = ((addr >> 5) & 1) as usize;
        let qacr = if idx == 0 { self.qacr0 } else { self.qacr1 };
        let area = (qacr >> 2) & 7;
        let dst = (area << 26) | (addr & 0x03FF_FFE0);
        let mut packet = [0u8; 32];
        packet.copy_from_slice(&self.sq[idx * 32..(idx + 1) * 32]);
        self.sq_flush_count += 1;
        match area {
            3 => {
                let base = (dst & 0x00FF_FFFF) as usize;
                for (i, &b) in packet.iter().enumerate() {
                    self.ram[(base + i) & (RAM_SIZE - 1)] = b;
                }
            }
            4 => {
                let sub = dst & 0x0180_0000;
                if sub == 0x0000_0000 {
                    self.submit_ta_packet(dst & 0x01FF_FFE0, packet);
                } else if sub == 0x0080_0000 {
                    self.yuv_push_packet(&packet);
                } else if sub == 0x0100_0000 {
                    let base = (dst & 0x007F_FFE0) as usize;
                    for (i, &b) in packet.iter().enumerate() {
                        self.vram[(base + i) & (VRAM_SIZE - 1)] = b;
                    }
                    self.mark_vram_range_dirty(base, 32);
                    self.ta_tex_bytes += 32;
                } else if sub == 0x0180_0000 {
                    for i in 0..8u32 {
                        let word = u32::from_le_bytes(
                            packet[(i as usize) * 4..(i as usize) * 4 + 4]
                                .try_into()
                                .unwrap(),
                        );
                        let off = vram32_offset(dst.wrapping_add(i * 4));
                        self.vram[off..off + 4].copy_from_slice(&word.to_le_bytes());
                        self.mark_vram_range_dirty(off, 4);
                    }
                }
            }
            1 => {
                if (dst & 0x0100_0000) == 0 {
                    let base = (dst & 0x007F_FFE0) as usize;
                    for (i, &b) in packet.iter().enumerate() {
                        self.vram[(base + i) & (VRAM_SIZE - 1)] = b;
                    }
                    self.mark_vram_range_dirty(base, 32);
                } else {
                    for i in 0..8u32 {
                        let word = u32::from_le_bytes(
                            packet[(i as usize) * 4..(i as usize) * 4 + 4]
                                .try_into()
                                .unwrap(),
                        );
                        let off = vram32_offset(dst.wrapping_add(i * 4));
                        self.vram[off..off + 4].copy_from_slice(&word.to_le_bytes());
                        self.mark_vram_range_dirty(off, 4);
                    }
                }
            }
            _ => {
                for i in 0..8u32 {
                    let word = u32::from_le_bytes(
                        packet[(i as usize) * 4..(i as usize) * 4 + 4]
                            .try_into()
                            .unwrap(),
                    );
                    self.write32(dst.wrapping_add(i * 4), word);
                }
            }
        }
    }

    /// SH-4 TMU clock prescaler shift on 200 MHz CPU cycles (50 MHz Pphi).
    /// Derived from flyinghead/flycast (`core/hw/sh4/modules/tmu.cpp`, GPL-2.0).
    #[inline]
    fn tmu_shift(&self, ch: usize) -> u32 {
        match self.tmu_tcr[ch] & 7 {
            0 => 4,
            1 => 6,
            2 => 8,
            3 => 10,
            4 => 12,
            _ => 4,
        }
    }

    fn tick_tmu(&mut self, steps: u64) {
        for ch in 0..3 {
            if (self.tmu_tstr & (1 << ch)) == 0 {
                continue;
            }
            let shift = self.tmu_shift(ch);
            self.tmu_frac[ch] += steps;
            let ticks = self.tmu_frac[ch] >> shift;
            self.tmu_frac[ch] &= (1u64 << shift) - 1;
            if ticks == 0 {
                continue;
            }
            if (self.tmu_tcnt[ch] as u64) >= ticks {
                self.tmu_tcnt[ch] -= ticks as u32;
            } else {
                self.tmu_tcr[ch] |= 0x0100; // UNF
                let rem = ticks - (self.tmu_tcnt[ch] as u64) - 1;
                let period = (self.tmu_tcor[ch] as u64) + 1;
                self.tmu_tcnt[ch] = self.tmu_tcor[ch].wrapping_sub((rem % period) as u32);
            }
        }
    }

    /// Fast check for whether either Holly or any SH-4 TMU channel has a
    /// pending unmasked interrupt source (used by intra-function AOT loops).
    #[inline(always)]
    pub fn irq_pending(&self) -> bool {
        self.irq_level != 0
            || (self.tmu_tcr[0] & 0x0120) == 0x0120
            || (self.tmu_tcr[1] & 0x0120) == 0x0120
            || (self.tmu_tcr[2] & 0x0120) == 0x0120
    }

    /// Highest-priority pending TMU interrupt, as encoded by SH-4 IPRA.
    /// This is a CPU event and does not use Holly's SB_ISTNRM source bits.
    #[inline(always)]
    pub fn tmu_interrupt(&self) -> Option<(u32, u8)> {
        if (self.tmu_tcr[0] & 0x0120) != 0x0120
            && (self.tmu_tcr[1] & 0x0120) != 0x0120
            && (self.tmu_tcr[2] & 0x0120) != 0x0120
        {
            return None;
        }
        self.tmu_interrupt_slow()
    }

    #[cold]
    #[inline(never)]
    fn tmu_interrupt_slow(&self) -> Option<(u32, u8)> {
        let ipra = self.register_value(0xFFD0_0004);
        (0..3)
            .filter_map(|ch| {
                let tcr = self.tmu_tcr[ch];
                if tcr & 0x0120 != 0x0120 {
                    return None;
                }
                let shift = 12 - ch * 4;
                let level = ((ipra >> shift) & 0xF) as u8;
                (level != 0).then_some((0x400 + ch as u32 * 0x20, level))
            })
            .max_by_key(|(_, level)| *level)
    }

    #[inline]
    fn tmu_read(&self, reg_phys: u32) -> Option<u32> {
        let v = match reg_phys {
            0x1FD8_0000 => self.tmu_tocr as u32,
            0x1FD8_0004 => self.tmu_tstr as u32,
            0x1FD8_0008 => self.tmu_tcor[0],
            0x1FD8_000C => self.tmu_tcnt[0],
            0x1FD8_0010 => self.tmu_tcr[0] as u32,
            0x1FD8_0014 => self.tmu_tcor[1],
            0x1FD8_0018 => self.tmu_tcnt[1],
            0x1FD8_001C => self.tmu_tcr[1] as u32,
            0x1FD8_0020 => self.tmu_tcor[2],
            0x1FD8_0024 => self.tmu_tcnt[2],
            0x1FD8_0028 => self.tmu_tcr[2] as u32,
            0x1FD8_002C => 0, // TCPR2 (unused on Dreamcast)
            _ => return None,
        };
        Some(v)
    }

    #[inline]
    fn tmu_write(&mut self, reg_phys: u32, v: u32) -> bool {
        match reg_phys {
            0x1FD8_0000 => self.tmu_tocr = (v as u8) & 1,
            0x1FD8_0004 => self.tmu_tstr = (v as u8) & 7,
            0x1FD8_0008 => self.tmu_tcor[0] = v,
            0x1FD8_0014 => self.tmu_tcor[1] = v,
            0x1FD8_0020 => self.tmu_tcor[2] = v,
            0x1FD8_000C => {
                self.tmu_tcnt[0] = v;
                self.tmu_frac[0] = 0;
            }
            0x1FD8_0018 => {
                self.tmu_tcnt[1] = v;
                self.tmu_frac[1] = 0;
            }
            0x1FD8_0024 => {
                self.tmu_tcnt[2] = v;
                self.tmu_frac[2] = 0;
            }
            0x1FD8_0010 => self.tmu_write_tcr(0, v, 0x013F),
            0x1FD8_001C => self.tmu_write_tcr(1, v, 0x013F),
            0x1FD8_0028 => self.tmu_write_tcr(2, v, 0x03FF),
            0x1FD8_002C => {} // TCPR2 (unused on Dreamcast)
            _ => return false,
        }
        true
    }

    #[inline]
    fn tmu_write_tcr(&mut self, ch: usize, value: u32, writable_mask: u16) {
        const UNF: u16 = 0x0100;
        let value = value as u16;
        let unf = self.tmu_tcr[ch] & value & UNF;
        self.tmu_tcr[ch] = (value & writable_mask & !UNF) | unf;
    }

    /// Initialize the PVR2 YUV420 -> YUV422 macroblock converter.
    /// Derived from flyinghead/flycast (`core/hw/pvr/pvr_mem.cpp`, GPL-2.0).
    fn yuv_init(&mut self) {
        self.yuv_x_curr = 0;
        self.yuv_y_curr = 0;
        self.yuv_index = 0;
        self.yuv_tex_cnt = 0;
        self.yuv_dest = (self.yuv_tex_base as usize) & (VRAM_SIZE - 1);
        let u_size = (self.yuv_tex_ctrl & 0x3F) as usize;
        let v_size = ((self.yuv_tex_ctrl >> 8) & 0x3F) as usize;
        self.yuv_blockcount = ((u_size + 1) * (v_size + 1)) as u32;
        self.yuv_x_size = (u_size + 1) * 16;
        self.yuv_y_size = (v_size + 1) * 16;
    }

    fn yuv_block8x8(&mut self, data: &[u8; 384], uv_base: usize, y_base: usize, out_base: usize) {
        let stride = self.yuv_x_size * 2;
        let mut uv_idx = uv_base;
        let mut y_idx = y_base;
        for row in 0..4 {
            let mut l0 = out_base + row * 2 * stride;
            let mut l1 = l0 + stride;
            for _ in 0..4 {
                let u = data[uv_idx];
                let v = data[uv_idx + 64];
                let y00 = data[y_idx];
                let y01 = data[y_idx + 1];
                let y10 = data[y_idx + 8];
                let y11 = data[y_idx + 9];

                self.vram[l0 & (VRAM_SIZE - 1)] = u;
                self.vram[(l0 + 1) & (VRAM_SIZE - 1)] = y00;
                self.vram[(l0 + 2) & (VRAM_SIZE - 1)] = v;
                self.vram[(l0 + 3) & (VRAM_SIZE - 1)] = y01;

                self.vram[l1 & (VRAM_SIZE - 1)] = u;
                self.vram[(l1 + 1) & (VRAM_SIZE - 1)] = y10;
                self.vram[(l1 + 2) & (VRAM_SIZE - 1)] = v;
                self.vram[(l1 + 3) & (VRAM_SIZE - 1)] = y11;

                uv_idx += 1;
                y_idx += 2;
                l0 += 4;
                l1 += 4;
            }
            uv_idx += 4;
            y_idx += 8;
        }
    }

    fn yuv_convert_macroblock(&mut self, data: &[u8; 384]) {
        self.yuv_tex_cnt = self.yuv_tex_cnt.wrapping_add(1);
        let dest = self.yuv_dest;
        let x_size = self.yuv_x_size;
        self.yuv_block8x8(data, 0, 128, dest);
        self.yuv_block8x8(data, 4, 192, dest + 16);
        self.yuv_block8x8(data, 32, 256, dest + x_size * 16);
        self.yuv_block8x8(data, 36, 320, dest + x_size * 16 + 16);
        self.mark_vram_range_dirty(dest, 16 * x_size * 2);

        self.yuv_dest = (self.yuv_dest + 32) & (VRAM_SIZE - 1);
        self.yuv_x_curr += 16;
        if self.yuv_x_curr >= self.yuv_x_size {
            self.yuv_dest = (self.yuv_dest + 15 * self.yuv_x_size * 2) & (VRAM_SIZE - 1);
            self.yuv_x_curr = 0;
            self.yuv_y_curr += 16;
            if self.yuv_y_curr >= self.yuv_y_size {
                self.yuv_y_curr = 0;
            }
        }
        if self.yuv_tex_cnt == self.yuv_blockcount {
            self.raise_ist(1 << 6); // holly_YUV_DMA
        }
    }

    fn yuv_push_packet(&mut self, packet: &[u8; 32]) {
        if self.yuv_blockcount == 0 {
            return;
        }
        if self.yuv_tex_cnt == self.yuv_blockcount {
            self.yuv_init();
        }
        if (self.yuv_tex_ctrl & (1 << 24)) != 0 {
            // yuv_form == 1 (512-byte YUV422 macroblock) not supported.
            self.yuv_unsupported_packets = self.yuv_unsupported_packets.wrapping_add(1);
            if self.yuv_unsupported_packets == 1 {
                eprintln!("unsupported PVR YUV422 conversion: 512-byte macroblocks are not implemented");
            }
            return;
        }
        let off = self.yuv_index * 32;
        self.yuv_buf[off..off + 32].copy_from_slice(packet);
        self.yuv_index += 1;
        if self.yuv_index == 12 {
            let mut block = [0u8; 384];
            block.copy_from_slice(&self.yuv_buf[..384]);
            self.yuv_index = 0;
            self.yuv_convert_macroblock(&block);
        }
    }

    #[inline]
    fn rtc_read(&self, phys: u32) -> Option<u32> {
        if !(0x0071_0000..=0x0071_000F).contains(&phys) {
            return None;
        }
        let v = match phys & !3 {
            0x0071_0000 => (self.rtc_secs >> 16) & 0xFFFF,
            0x0071_0004 => self.rtc_secs & 0xFFFF,
            0x0071_0008 => self.rtc_write_enable & 1,
            _ => 0,
        };
        Some(v)
    }

    #[inline]
    fn rtc_write(&mut self, phys: u32, value: u32) -> bool {
        if !(0x0071_0000..=0x0071_000F).contains(&phys) {
            return false;
        }
        match phys & !3 {
            0x0071_0000 if self.rtc_write_enable & 1 != 0 => {
                self.rtc_secs = (self.rtc_secs & 0x0000_FFFF) | ((value & 0xFFFF) << 16);
            }
            0x0071_0004 if self.rtc_write_enable & 1 != 0 => {
                self.rtc_secs = (self.rtc_secs & 0xFFFF_0000) | (value & 0xFFFF);
            }
            0x0071_0008 => {
                self.rtc_write_enable = value & 1;
            }
            _ => {}
        }
        true
    }

    #[inline(always)]
    pub fn read8(&mut self, addr: u32) -> u8 {
        if let Some(o) = Self::ram_offset(addr) {
            return self.ram[o];
        }
        self.read8_slow(addr)
    }

}
