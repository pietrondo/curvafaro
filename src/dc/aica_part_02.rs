impl Aica {
    pub fn new() -> Aica {
        const PART: [f64; 4] = [1.0, 6.0 / 7.0, 3.0 / 4.0, 3.0 / 5.0];
        const SAMPLE_RATE: f64 = 44100.0;
        let mut decay_step = [0u32; 64];
        let mut attack_coef = [0u32; 64];
        for r in 2..64 {
            let scale = PART[(r - 2) & 3] / (1u32 << ((r - 2) >> 2)) as f64;
            let decay_samples = 118200.0 * scale * SAMPLE_RATE / 1000.0;
            decay_step[r] = ((0x3FFu32 << 16) as f64 / decay_samples + 0.5) as u32;
            let attack_samples = 8100.0 * scale * SAMPLE_RATE / 1000.0;
            let coef = (1039.0f64 / 16.0).ln() / attack_samples * 4294967296.0;
            attack_coef[r] = if r >= 62 || coef >= 4294967295.0 {
                0xFFFF_FFFF
            } else {
                coef as u32
            };
        }
        Aica {
            reg: [0; REG_SIZE],
            timers: [Timer::new(); 3],
            channels: [Channel::new(); 64],
            keyed: [false; 64],
            decay_step,
            attack_coef,
            att_lut: (0..2048).map(|i| (-(i as f32) / 64.0).exp2()).collect(),
            out: Vec::with_capacity(OUT_CAP_DEFAULT),
            out_cap: OUT_CAP_DEFAULT,
            audible_samples: 0,
            key_ons: 0,
            arm_interrupt: false,
            arm_level: 0,
            dma_pending: false,
            arm_resets: 0,
            // L'ARM7 parte fermo: lo avvia il rilascio di ARMRST (bit 0 = 0),
            // come in dc-recomp (kArmRst: value == 1 tiene in reset).
            arm_hold: true,
        }
    }

    #[inline]
    fn reg16(&self, slot: u32) -> u16 {
        let o = self.offset_for(slot & !3, 2);
        u16::from_le_bytes([self.reg[o], self.reg[o + 1]])
    }

    #[inline]
    fn ch_reg16(&self, ch: usize, off: u32) -> u16 {
        self.reg16((ch as u32) * 0x80 + off)
    }

    #[inline]
    fn extract_lane(slot_val: u32, off: u32, size: u32) -> u32 {
        let shift = (off & 3) * 8;
        match size {
            1 => (slot_val >> shift) & 0xFF,
            2 => (slot_val >> shift) & 0xFFFF,
            _ => slot_val,
        }
    }

    /// Offset di un accesso: la finestra e' di 32 KB e un accesso non puo'
    /// uscire dal fondo.
    fn offset_for(&self, off: u32, size: usize) -> usize {
        let o = (off & 0x7FFF) as usize;
        if o + size > REG_SIZE {
            REG_SIZE - size
        } else {
            o
        }
    }

    /// Valore grezzo di un registro a 32 bit.
    pub fn raw32(&self, off: u32) -> u32 {
        let o = self.offset_for(off, 4);
        u32::from_le_bytes([self.reg[o], self.reg[o + 1], self.reg[o + 2], self.reg[o + 3]])
    }

    fn set_raw32(&mut self, off: u32, value: u32) {
        let o = (off & 0x7FFF) as usize;
        self.reg[o..o + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn set_bit(&mut self, off: u32, bit: u32) {
        let value = self.raw32(off) | (1 << bit);
        self.set_raw32(off, value);
    }

    fn clear_bits(&mut self, off: u32, mask: u32) {
        let value = self.raw32(off) & !mask;
        self.set_raw32(off, value);
    }

    /// Registro MCIEB: le fonti di interrupt abilitate verso lo SH4.
    pub fn mcieb(&self) -> u32 {
        self.raw32(MCIEB)
    }

    /// Registro MCIPD: gli interrupt in attesa verso lo SH4.
    pub fn mcipd(&self) -> u32 {
        self.raw32(MCIPD)
    }

    /// True when any enabled AICA interrupt source is pending for the SH-4.
    pub fn sh4_irq(&self) -> bool {
        (self.raw32(MCIEB) & self.raw32(MCIPD) & 0x7FF) != 0
    }

    /// Lettura dalla finestra dei registri (1, 2 o 4 byte).
    pub fn read(&mut self, off: u32, size: u32) -> u32 {
        let off = off & 0x7FFF;
        let slot = off & !3;
        match slot {
            0x2800 => {
                let v = ((self.reg16(0x2800) & 0xFF0F) | 0x0010) as u32;
                return Self::extract_lane(v, off, size);
            }
            0x2808 => return Self::extract_lane(0x0900, off, size),
            0x2810 => {
                let ch = ((self.reg16(0x280C) >> 8) & 63) as usize;
                let c = &mut self.channels[ch];
                let eg = if c.active {
                    ((c.eg >> 16) as u32) << 3
                } else {
                    0x1FFF
                };
                let v = (if c.looped { 0x8000 } else { 0 })
                    | ((c.state as u32) << 13)
                    | (eg & 0x1FFF);
                c.looped = false;
                return Self::extract_lane(v, off, size);
            }
            0x2814 => {
                let ch = ((self.reg16(0x280C) >> 8) & 63) as usize;
                let v = self.channels[ch].pos & 0xFFFF;
                return Self::extract_lane(v, off, size);
            }
            TIMER_A | TIMER_B | TIMER_C => {
                let index = ((slot - TIMER_A) / 4) as usize;
                let v = ((self.reg16(slot) & 0x0700) as u32) | self.timers[index].count as u32;
                return Self::extract_lane(v, off, size);
            }
            REG_L => return self.arm_level as u32,
            _ => {}
        }
        let o = self.offset_for(off, size as usize);
        match size {
            1 => self.reg[o] as u32,
            2 => u16::from_le_bytes([self.reg[o], self.reg[o + 1]]) as u32,
            _ => {
                if off == ARMRST {
                    // ARMRST e VREG sono i due byte bassi di ARMRST.
                    return (self.raw32(VREG) << 8) | (self.raw32(ARMRST) & 0xFF);
                }
                u32::from_le_bytes([self.reg[o], self.reg[o + 1], self.reg[o + 2], self.reg[o + 3]])
            }
        }
    }

    /// Scrittura nella finestra dei registri; restituisce gli eventi da
    /// propagare a chi gestisce l'hardware.
    pub fn write(&mut self, off: u32, size: u32, value: u32) -> u8 {
        let off = off & 0x7FFF;
        let slot = off & !3;
        if slot < 0x2000 {
            self.write_raw(off, size, value);
            if (slot & 0x7F) == 0 {
                let v = self.reg16(slot);
                if (v & 0x8000) != 0 {
                    let cleared = v & 0x7FFF;
                    let o = self.offset_for(slot, 2);
                    self.reg[o..o + 2].copy_from_slice(&cleared.to_le_bytes());
                    self.key_execute();
                }
            }
            return 0;
        }
        match slot {
            SCIEB => {
                self.write_raw(off, size, value);
                self.set_raw32(SCIEB, self.raw32(SCIEB) & 0x7FF);
                self.update_arm();
                0
            }
            SCIPD => {
                // Gli altri bit sono read-only: si puo' scrivere solo SCPU.
                let shifted = value << ((off & 3) * 8);
                if shifted & (1 << 5) != 0 {
                    self.set_bit(SCIPD, 5);
                    self.update_arm();
                }
                0
            }
            SCIRE => {
                // Scrivere 1 cancella il bit corrispondente di SCIPD.
                let shifted = value << ((off & 3) * 8);
                self.clear_bits(SCIPD, shifted);
                self.update_arm();
                0
            }
            MCIEB => {
                self.write_raw(off, size, value);
                self.set_raw32(MCIEB, self.raw32(MCIEB) & 0x7FF);
                self.update_sh4()
            }
            MCIPD => {
                let shifted = value << ((off & 3) * 8);
                if shifted & (1 << 5) != 0 {
                    self.set_bit(MCIPD, 5);
                    self.update_sh4()
                } else {
                    0
                }
            }
            MCIRE => {
                let shifted = value << ((off & 3) * 8);
                self.clear_bits(MCIPD, shifted);
                self.update_sh4()
            }
            TIMER_A | TIMER_B | TIMER_C => {
                self.write_raw(off, size, value);
                let index = ((slot - TIMER_A) / 4) as usize;
                self.timer_write(index, (off & 3) == 0);
                0
            }
            DMA_CTRL => {
                self.write_raw(off, size, value);
                self.dma_pending = true;
                EV_DMA
            }
            ARMRST => {
                self.write_raw(off, size, value);
                if (off & 3) != 0 {
                    return 0;
                }
                // Bit 0: 1 tiene l'ARM7 in reset, 0 lo rilascia (dc-recomp,
                // Aica::reg_write: kArmRst).
                let hold = value & 1 != 0;
                if hold != self.arm_hold {
                    self.arm_hold = hold;
                    if hold {
                        EV_ARM_HOLD
                    } else {
                        self.arm_resets += 1;
                        EV_ARM_RESET
                    }
                } else {
                    0
                }
            }
            REG_M => {
                self.write_raw(off, size, value);
                // Il bit 0 accetta l'interrupt in attesa.
                if (off & 3) == 0 && value & 1 != 0 {
                    self.arm_interrupt = false;
                }
                0
            }
            _ => {
                self.write_raw(off, size, value);
                0
            }
        }
    }

    fn key_execute(&mut self) {
        for i in 0..64 {
            let on = (self.ch_reg16(i, 0) & 0x4000) != 0;
            if on == self.keyed[i] {
                continue;
            }
            self.keyed[i] = on;
            if on {
                self.channels[i] = Channel::keyed_on();
                self.key_ons += 1;
            } else if self.channels[i].active {
                self.channels[i].state = 3;
            }
        }
    }

    fn eg_rate(&self, ch: usize, r: u32) -> usize {
        if r == 0 {
            return 0;
        }
        let q5 = self.ch_reg16(ch, 0x14) as u32;
        let q6 = self.ch_reg16(ch, 0x18) as u32;
        let krs = (q5 >> 10) & 15;
        let mut rate = (r as i32) * 2;
        if krs != 15 {
            let mut oct = ((q6 >> 11) & 15) as i32;
            if (oct & 8) != 0 {
                oct -= 16;
            }
            rate += (krs as i32 + oct) * 2 + ((q6 >> 9) & 1) as i32;
        }
        rate.clamp(0, 63) as usize
    }

    fn advance_channel_by(&mut self, ch: usize, advances: u64) {
        if advances == 0 {
            return;
        }
        let q0 = self.ch_reg16(ch, 0x00);
        let lsa = self.ch_reg16(ch, 0x08) as u32;
        let lea = self.ch_reg16(ch, 0x0C) as u32;
        let q5 = self.ch_reg16(ch, 0x14);
        let looping = (q0 & 0x200) != 0;
        let c = &mut self.channels[ch];
        let pos = c.pos;
        let to_end = if pos < lea { (lea - pos) as u64 } else { 1 };

        if !looping {
            if advances < to_end {
                c.pos = pos + advances as u32;
                if (q5 & 0x4000) != 0 && c.state == 0 && c.pos >= lsa {
                    c.state = 1;
                }
                return;
            }
            c.looped = true;
            c.pos = pos.wrapping_add((to_end - 1) as u32);
            c.active = false;
            c.state = 3;
            c.eg = 0x3FF << 16;
            return;
        }

        let (next_pos, wrapped) = if advances < to_end {
            (pos + advances as u32, false)
        } else {
            let loop_start = if lsa < lea { lsa } else { 0 };
            let loop_len = if lea > loop_start { (lea - loop_start) as u64 } else { 1 };
            let remaining = advances - to_end;
            (loop_start + (remaining % loop_len) as u32, true)
        };
        c.pos = next_pos;
        if wrapped {
            c.looped = true;
        }
        if (q5 & 0x4000) != 0 && c.state == 0 && c.pos >= lsa {
            c.state = 1;
        }
    }

    fn envelope_channel(&mut self, ch: usize) {
        let q4 = self.ch_reg16(ch, 0x10) as u32;
        let q5 = self.ch_reg16(ch, 0x14) as u32;
        match self.channels[ch].state {
            0 => {
                let coef = self.attack_coef[self.eg_rate(ch, q4 & 31)];
                let c = &mut self.channels[ch];
                if coef == 0xFFFF_FFFF {
                    c.eg = 0;
                } else {
                    let delta = ((c.eg as u32 as u64 + (16u64 << 16)) * coef as u64) >> 32;
                    c.eg = c.eg.wrapping_sub(delta as i32);
                }
                if c.eg <= 0 {
                    c.eg = 0;
                    if (q5 & 0x4000) == 0 {
                        c.state = 1;
                    }
                }
                return;
            }
            1 => {
                if ((self.channels[ch].eg >> 21) as u32) >= ((q5 >> 5) & 31) {
                    self.channels[ch].state = 2;
                    let step = self.decay_step[self.eg_rate(ch, q4 >> 11)];
                    self.channels[ch].eg = self.channels[ch].eg.wrapping_add(step as i32);
                } else {
                    let step = self.decay_step[self.eg_rate(ch, (q4 >> 6) & 31)];
                    self.channels[ch].eg = self.channels[ch].eg.wrapping_add(step as i32);
                }
            }
            2 => {
                let step = self.decay_step[self.eg_rate(ch, q4 >> 11)];
                self.channels[ch].eg = self.channels[ch].eg.wrapping_add(step as i32);
            }
            _ => {
                let step = self.decay_step[self.eg_rate(ch, q5 & 31)];
                self.channels[ch].eg = self.channels[ch].eg.wrapping_add(step as i32);
            }
        }
        let c = &mut self.channels[ch];
        if c.eg >= (0x3FF << 16) {
            c.eg = 0x3FF << 16;
            c.active = false;
            c.state = 3;
        }
    }

    /// Raw sample of channel `ch` at its current position, as a signed 16-bit
    /// value. PCMS: 0 = PCM16, 1 = PCM8, 2/3 = Yamaha ADPCM (low nibble first).
    fn fetch_sample(&mut self, ch: usize, wave: &[u8]) -> i32 {
        if wave.is_empty() {
            return 0;
        }
        let q0 = self.ch_reg16(ch, 0x00) as usize;
        let sa = ((q0 & 0x7F) << 16) | self.ch_reg16(ch, 0x04) as usize;
        let pos = self.channels[ch].pos as usize;
        let byte = |at: usize| wave.get(at & WAVE_MASK).copied().unwrap_or(0);
        match (q0 >> 7) & 3 {
            0 => {
                let at = sa + pos * 2;
                i16::from_le_bytes([byte(at), byte(at + 1)]) as i32
            }
            1 => ((byte(sa + pos) as i8) as i32) << 8,
            _ => {
                let lsa = self.ch_reg16(ch, 0x08) as u32;
                let c = &mut self.channels[ch];
                let target = pos as u32;
                if target + 1 < c.adpcm_next {
                    // The play position jumped back (loop): resume from the
                    // state saved at the loop start, or decode from the top.
                    match c.adpcm_loop {
                        Some((sample, quant)) if lsa <= target => {
                            c.adpcm_sample = sample;
                            c.adpcm_quant = quant;
                            c.adpcm_next = lsa;
                        }
                        _ => {
                            c.adpcm_sample = 0;
                            c.adpcm_quant = ADPCM_QUANT_MIN;
                            c.adpcm_next = 0;
                        }
                    }
                }
                while c.adpcm_next <= target {
                    let index = c.adpcm_next;
                    if index == lsa && c.adpcm_loop.is_none() {
                        c.adpcm_loop = Some((c.adpcm_sample, c.adpcm_quant));
                    }
                    let packed = byte(sa + (index as usize >> 1));
                    let nibble = if index & 1 == 0 { packed & 15 } else { packed >> 4 };
                    adpcm_step(&mut c.adpcm_sample, &mut c.adpcm_quant, nibble);
                    c.adpcm_next += 1;
                }
                c.adpcm_sample
            }
        }
    }

    /// Linear gain of the 3 dB-step level fields (DISDL, IMXL, MVOL): 0 mutes.
    fn level_gain(level: u32) -> f32 {
        if level == 0 {
            0.0
        } else {
            (-((15 - level.min(15)) as f32) / 2.0).exp2()
        }
    }

    /// Left/right gains of a 5-bit pan (Flycast `sgc_if.cpp:UpdateAtts`):
    /// bit 4 set attenuates the right side; clear attenuates the left side.
    /// `(~pan) & 0xF` is the send-level index (0 = muted).
    fn pan_gains(pan: u32) -> (f32, f32) {
        let side = Self::level_gain((!pan) & 15);
        if pan & 0x10 != 0 {
            (1.0, side)
        } else {
            (side, 1.0)
        }
    }

    /// Direct-output contribution of channel `ch`, before it advances.
    /// Channels routed only to the effect DSP (DISDL = 0, IMXL > 0) are mixed
    /// dry at their send level: the DSP is not emulated, and without this the
    /// music that the sound driver sends through reverb would be silent.
    fn channel_output(&mut self, ch: usize, wave: &[u8]) -> (f32, f32) {
        let q9 = self.ch_reg16(ch, 0x24) as u32;
        let disdl = (q9 >> 8) & 15;
        let imxl = (self.ch_reg16(ch, 0x20) as u32 >> 4) & 15;
        let send = if disdl != 0 { disdl } else { imxl };
        if send == 0 {
            return (0.0, 0.0);
        }
        let tl = (self.ch_reg16(ch, 0x28) as u32 >> 8) & 0xFF;
        let eg = ((self.channels[ch].eg >> 16).clamp(0, 0x3FF)) as u32;
        let att = (tl * 4 + eg) as usize;
        if att >= 0x3FF {
            return (0.0, 0.0);
        }
        let gain = self.att_lut[att] * Self::level_gain(send);
        let sample = self.fetch_sample(ch, wave) as f32 * gain;
        let (left, right) = Self::pan_gains(q9 & 0x1F);
        (sample * left, sample * right)
    }

    fn push_out(&mut self, left: f32, right: f32) {
        if self.out.len() + 2 > self.out_cap {
            let half = (self.out.len() / 2) & !1;
            self.out.drain(..half);
        }
        let l = left.clamp(-32768.0, 32767.0) as i16;
        let r = right.clamp(-32768.0, 32767.0) as i16;
        if l != 0 || r != 0 {
            self.audible_samples += 1;
        }
        self.out.push(l);
        self.out.push(r);
    }

    fn step_channels(&mut self, wave: &[u8]) {
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for ch in 0..64 {
            if !self.channels[ch].active {
                continue;
            }
            let (l, r) = self.channel_output(ch, wave);
            left += l;
            right += r;
            let q6 = self.ch_reg16(ch, 0x18) as u32;
            let mut oct = ((q6 >> 11) & 15) as i32;
            if (oct & 8) != 0 {
                oct -= 16;
            }
            let shift = (oct + 8).clamp(0, 20) as u32;
            let step = (1024u32 + (q6 & 0x7FF)).wrapping_shl(shift);
            let phase = self.channels[ch].frac as u64 + step as u64;
            let advances = phase >> 18;
            self.channels[ch].frac = (phase & 0x3FFFF) as u32;
            self.advance_channel_by(ch, advances);
            if self.channels[ch].active {
                self.envelope_channel(ch);
            }
        }
        let master = Self::level_gain(self.reg16(0x2800) as u32 & 15);
        self.push_out(left * master, right * master);
    }

}
