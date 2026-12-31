impl Aica {
    fn write_raw(&mut self, off: u32, size: u32, value: u32) {
        let o = self.offset_for(off, size as usize);
        match size {
            1 => self.reg[o] = value as u8,
            2 => self.reg[o..o + 2].copy_from_slice(&(value as u16).to_le_bytes()),
            _ => self.reg[o..o + 4].copy_from_slice(&value.to_le_bytes()),
        }
    }

    /// Il divisore e il valore iniziale del timer sono stati aggiornati.
    fn timer_write(&mut self, index: usize, load_count: bool) {
        let value = self.raw32(TIMER_A + 4 * index as u32);
        let md = ((value >> 8) & 7) as u8;
        let timer = &mut self.timers[index];
        if load_count {
            timer.count = (value & 0xFF) as u8;
        }
        if md != timer.md {
            timer.md = md;
            timer.step = 1u32 << md;
        }
    }

    /// Ricalcola l'interrupt in attesa per l'ARM7 (SCIEB & SCIPD).
    fn update_arm(&mut self) {
        let pending = self.raw32(SCIEB) & self.raw32(SCIPD) & 0x7FF;
        // La linea di interrupt segue le sorgenti in attesa: quando il
        // driver del suono le acknowledge (SCIRE) la linea va deassertata,
        // altrimenti l'ARM7 ripeterebbe il handler all'infinito
        // (Flycast, core/hw/arm7/arm_mem.cpp: interruptChange).
        self.arm_interrupt = pending != 0;
        self.arm_level = if pending != 0 { self.level(pending) } else { 0 };
    }

    /// Livello L massimo fra gli interrupt in attesa (SCILV0/1/2).
    /// Le sorgenti >= 7 condividono il bit 7 (dc-recomp, src/aica/aica.cpp).
    fn level(&self, pending: u32) -> u8 {
        let mut best = 0u8;
        for bit in 0..11u32 {
            if pending & (1 << bit) != 0 {
                let b = bit.min(7);
                let mut level = 0u8;
                if self.raw32(SCILV0) & (1 << b) != 0 {
                    level |= 1;
                }
                if self.raw32(SCILV1) & (1 << b) != 0 {
                    level |= 2;
                }
                if self.raw32(SCILV2) & (1 << b) != 0 {
                    level |= 4;
                }
                if level > best {
                    best = level;
                }
            }
        }
        best
    }

    /// Se un interrupt AICA e' abilitato verso la SH4 va consegnato.
    fn update_sh4(&mut self) -> u8 {
        if self.raw32(MCIEB) & self.raw32(MCIPD) & 0x7FF != 0 {
            EV_SH4_IRQ
        } else {
            0
        }
    }

    /// Un campione audio: i canali producono un campione stereo in `out`
    /// (letto da `wave`, la wave memory), i timer avanzano e si segnala la
    /// fine del campione.
    pub fn tick_sample(&mut self, wave: &[u8]) -> u8 {
        self.step_channels(wave);
        for index in 0..3 {
            self.step_timer(index);
        }
        self.set_bit(SCIPD, 10);
        self.set_bit(MCIPD, 10);
        self.update_arm();
        self.update_sh4()
    }

    fn step_timer(&mut self, index: usize) {
        let timer = &mut self.timers[index];
        if timer.step == 0 {
            timer.step = 1;
        }
        timer.step -= 1;
        if timer.step == 0 {
            timer.step = 1u32 << timer.md;
            timer.count = timer.count.wrapping_add(1);
            if timer.count == 0 {
                // Overflow: il timer segnala il suo interrupt (TimerA=6).
                let bit = 6 + index as u32;
                self.set_bit(SCIPD, bit);
                self.set_bit(MCIPD, bit);
            }
        }
    }

    /// Fine del DMA interno: DEXE torna a zero e arriva l'interrupt.
    pub fn dma_done(&mut self) -> u8 {
        let ctrl = self.raw32(DMA_CTRL);
        self.set_raw32(DMA_CTRL, ctrl & !1);
        self.set_bit(MCIPD, 4);
        self.set_bit(SCIPD, 4);
        self.update_arm();
        self.update_sh4()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Il campione audio deve alzare l'interrupt AICA verso la SH4.
    #[test]
    fn il_campione_alza_l_interrupt_aica_verso_lo_sh4() {
        let mut a = Aica::new();
        a.write(MCIEB, 4, 1 << 10);
        assert_eq!(a.tick_sample(&[]) & EV_SH4_IRQ, EV_SH4_IRQ);
    }

    /// Scrivere ARMRST riavvia l'ARM7.
    #[test]
    fn armrst_riavvia_l_arm7() {
        let mut a = Aica::new();
        assert_eq!(a.write(ARMRST, 1, 0), EV_ARM_RESET);
        assert_eq!(a.arm_resets, 1);
    }

    /// ARMRST=1 tiene l'ARM7 fermo, ARMRST=0 lo rilascia.
    #[test]
    fn armrst_uno_ferma_e_zero_rilascia_l_arm7() {
        let mut a = Aica::new();
        // All'inizio l'ARM7 e' fermo: ARMRST=1 non cambia niente.
        assert_eq!(a.write(ARMRST, 1, 1), 0);
        assert_eq!(a.write(ARMRST, 1, 0), EV_ARM_RESET);
        // Una seconda scrittura identica non riavvia l'ARM7.
        assert_eq!(a.write(ARMRST, 1, 0), 0);
    }

    /// La linea di interrupt verso l'ARM7 va deassertata quando il driver
    /// acknowledge la sorgente: altrimenti l'ARM7 ripeterebbe il handler.
    #[test]
    fn scire_deasserta_l_interrupt_arm7() {
        let mut a = Aica::new();
        a.write(SCIEB, 4, 1 << 6);
        for _ in 0..256 {
            a.tick_sample(&[]);
        }
        assert!(a.arm_interrupt);
        a.write(SCIRE, 4, 1 << 6);
        assert!(!a.arm_interrupt);
    }

    /// SCIPD si cancella scrivendo 1 in SCIRE.
    #[test]
    fn scire_cancella_i_bit_di_scipd() {
        let mut a = Aica::new();
        a.write(SCIEB, 4, 0x7FF);
        a.tick_sample(&[]);
        assert_ne!(a.raw32(SCIPD) & (1 << 10), 0);
        a.write(SCIRE, 4, 1 << 10);
        assert_eq!(a.raw32(SCIPD) & (1 << 10), 0);
    }

    #[test]
    fn kyonex_starts_channel_advances_ca_and_sets_lp_on_loop_or_oneshot() {
        let mut a = Aica::new();
        // Configure channel 2: loop enabled, LEA=4, LSA=1, OCT=0, FNS=0 (1 sample/tick).
        let ch = 2u32 * 0x80;
        a.write(ch + 0x08, 2, 1); // LSA
        a.write(ch + 0x0C, 2, 4); // LEA
        a.write(ch + 0x10, 2, 0x001F); // fast AR
        a.write(ch + 0x14, 2, 0x001F); // fast RR
        a.write(ch + 0x18, 2, 0); // OCT=0, FNS=0
        // 1-byte write to +1 sets KYONB (0x40) | LPCTL (0x02) | KYONEX (0x80).
        a.write(ch + 0x01, 1, 0xC2);
        assert_eq!(a.key_ons, 1);
        assert!(a.channels[2].active);

        // Select channel 2 via 1-byte write to MSLC high byte (0x280D).
        a.write(0x280D, 1, 2);
        assert_eq!(a.read(0x2814, 2), 0);
        a.tick_sample(&[]);
        a.tick_sample(&[]);
        assert_eq!(a.read(0x2814, 2), 2);
        a.tick_sample(&[]);
        a.tick_sample(&[]); // wraps 3 -> LSA (1) and sets LP
        assert_eq!(a.read(0x2814, 2), 1);
        let lp_status = a.read(0x2810, 2);
        assert_ne!(lp_status & 0x8000, 0);
        // LP clears on read.
        assert_eq!(a.read(0x2810, 2) & 0x8000, 0);

        // Key-off moves channel to release state (3) and eventually stops it.
        a.write(ch + 0x01, 1, 0x80);
        assert_eq!(a.channels[2].state, 3);

        // One-shot channel stops cleanly at LEA.
        let ch3 = 3u32 * 0x80;
        a.write(ch3 + 0x0C, 2, 2); // LEA=2
        a.write(ch3 + 0x18, 2, 0);
        a.write(ch3 + 0x01, 1, 0xC0); // KYONB | KYONEX, no loop
        a.write(0x280D, 1, 3);
        a.tick_sample(&[]);
        a.tick_sample(&[]);
        assert!(!a.channels[3].active);
        assert_ne!(a.read(0x2810, 2) & 0x8000, 0);
        assert_eq!(a.read(0x2810, 2) & 0x1FFF, 0x1FFF);
    }

    /// Key on a looping channel with instant attack, full level and centre pan.
    fn key_on_loud(a: &mut Aica, ch: u32, pcms: u32, sa: u32, lea: u32) {
        let base = ch * 0x80;
        a.write(base + 0x04, 2, sa & 0xFFFF);
        a.write(base + 0x08, 2, 0); // LSA
        a.write(base + 0x0C, 2, lea);
        a.write(base + 0x10, 2, 0x001F); // AR = 31: instant attack
        a.write(base + 0x14, 2, 0x001F);
        a.write(base + 0x18, 2, 0); // OCT=0, FNS=0: one sample per tick
        a.write(base + 0x24, 2, 0x0F00); // DISDL=15, DIPAN=0
        a.write(base + 0x28, 2, 0); // TL=0
        a.write(0x2800, 2, 0x000F); // MVOL=15
        // KYONEX | KYONB | LPCTL | PCMS | SA high bits.
        a.write(base, 2, 0xC200 | (pcms << 7) | ((sa >> 16) & 0x7F));
    }

    #[test]
    fn pcm16_channel_mixes_wave_memory_to_stereo_output() {
        let mut a = Aica::new();
        let mut wave = vec![0u8; 0x20_0000];
        for (i, s) in [1000i16, -2000, 3000, -4000].iter().enumerate() {
            wave[0x1000 + i * 2..0x1002 + i * 2].copy_from_slice(&s.to_le_bytes());
        }
        key_on_loud(&mut a, 0, 0, 0x1000, 4);
        a.tick_sample(&wave); // attack tick: envelope starts below full level
        a.out.clear();
        a.tick_sample(&wave);
        a.tick_sample(&wave);
        assert_eq!(a.out, [-2000, -2000, 3000, 3000]);
        assert!(a.audible_samples >= 2);
    }

    #[test]
    fn pan_mutes_one_side_and_zero_direct_level_falls_back_to_dsp_send() {
        let mut a = Aica::new();
        let mut wave = vec![0u8; 0x20_0000];
        wave[0..2].copy_from_slice(&8000i16.to_le_bytes());
        wave[2..4].copy_from_slice(&8000i16.to_le_bytes());
        key_on_loud(&mut a, 1, 0, 0, 2);
        a.write(0x80 + 0x24, 2, 0x0F1F); // DIPAN bit 4 + (~0x1F & 0xF == 0): right silent
        a.tick_sample(&wave);
        a.out.clear();
        a.tick_sample(&wave);
        assert_eq!(a.out, [8000, 0]);

        // DISDL = 0 but IMXL = 15: mixed dry at the DSP send level.
        a.write(0x80 + 0x24, 2, 0x0000);
        a.write(0x80 + 0x20, 2, 0x00F0);
        a.out.clear();
        a.tick_sample(&wave);
        assert_eq!(a.out, [8000, 8000]);
    }

    #[test]
    fn adpcm_channel_decodes_nibbles_and_restarts_at_the_loop() {
        let mut a = Aica::new();
        let mut wave = vec![0u8; 0x20_0000];
        // Nibbles 7,7,7,7 (low first): the signal ramps up.
        wave[0x400] = 0x77;
        wave[0x401] = 0x77;
        key_on_loud(&mut a, 2, 2, 0x400, 4);
        let mut expected = Vec::new();
        let (mut s, mut q) = (0, ADPCM_QUANT_MIN);
        for _ in 0..4 {
            adpcm_step(&mut s, &mut q, 7);
            expected.push(s);
        }
        let mut got = Vec::new();
        for _ in 0..5 {
            a.out.clear();
            let before = a.channels[2].pos;
            a.tick_sample(&wave);
            got.push((before, a.out[1]));
        }
        assert!(expected.windows(2).all(|w| w[1] > w[0]));
        // Sample 0 is decoded at full level from the second tick on; after
        // the loop (LEA = 4) position 0 decodes the first value again.
        assert_eq!(got[1], (1, expected[1] as i16));
        assert_eq!(got[4], (0, expected[0] as i16));
    }

    #[test]
    fn out_queue_drops_the_oldest_half_when_full() {
        let mut a = Aica::new();
        a.out_cap = 8;
        for _ in 0..5 {
            a.tick_sample(&[]);
        }
        assert!(a.out.len() <= 8);
        assert_eq!(a.out.len() % 2, 0);
    }

    #[test]
    fn timer_write_loads_initial_count_and_scilv_shares_bit7() {
        let mut a = Aica::new();
        a.write(TIMER_A, 2, 0x00F0);
        assert_eq!(a.read(TIMER_A, 2) & 0xFF, 0xF0);
        // High byte write must not clobber loaded count.
        a.write(TIMER_A + 1, 1, 0x02);
        assert_eq!(a.read(TIMER_A, 2), 0x02F0);

        // Source 10 (sample interrupt) shares bit 7 of SCILV0/1/2.
        a.write(SCILV0, 2, 1 << 7);
        a.write(SCILV2, 2, 1 << 7);
        a.write(SCIEB, 4, 1 << 10);
        a.tick_sample(&[]);
        assert_eq!(a.read(REG_L, 1), 5);
    }
}
