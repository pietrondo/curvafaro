// SPDX-License-Identifier: GPL-2.0-or-later
// Derivato da: flyinghead/flycast (https://github.com/flyinghead/flycast) - GPL-2.0 -
// mappa dei registri AICA, semantica dei timer, degli interrupt e del DMA interno.
//! Registri dell'AICA: timer, interrupt, DMA interno e mailbox con l'ARM7.
//!
//! La mappa dei registri e' quella di Flycast (core/hw/aica/aica.h): timer
//! A/B/C a 0x2890, interrupt della CPU a 0x289C-0x28B0, interrupt della SH4 a
//! 0x28B4-0x28BC, DMA interno a 0x2880-0x288C, reset dell'ARM7 a 0x2C00 e
//! mailbox L/M a 0x2D00.

/// La finestra dei registri e' di 32 KB, come in Flycast (aica_reg).
pub const REG_SIZE: usize = 0x8000;

pub const TIMER_A: u32 = 0x2890;
pub const TIMER_B: u32 = 0x2894;
pub const TIMER_C: u32 = 0x2898;
pub const SCIEB: u32 = 0x289C;
pub const SCIPD: u32 = 0x28A0;
pub const SCIRE: u32 = 0x28A4;
pub const SCILV0: u32 = 0x28A8;
pub const SCILV1: u32 = 0x28AC;
pub const SCILV2: u32 = 0x28B0;
pub const MCIEB: u32 = 0x28B4;
pub const MCIPD: u32 = 0x28B8;
pub const MCIRE: u32 = 0x28BC;
pub const DMA_ADDR_HI: u32 = 0x2880;
pub const DMA_ADDR_LO: u32 = 0x2884;
pub const DMA_REG: u32 = 0x2888;
pub const DMA_CTRL: u32 = 0x288C;
pub const ARMRST: u32 = 0x2C00;
pub const VREG: u32 = 0x2C01;
pub const REG_L: u32 = 0x2D00;
pub const REG_M: u32 = 0x2D04;

/// Il guest ha scritto ARMRST: l'ARM7 va riavviato.
pub const EV_ARM_RESET: u8 = 1;
/// C'e' un interrupt AICA da consegnare allo SH4.
pub const EV_SH4_IRQ: u8 = 2;
/// Il DMA interno deve partire.
pub const EV_DMA: u8 = 4;
/// L'ARM7 deve restare fermo: il guest lo tiene in reset con ARMRST.
pub const EV_ARM_HOLD: u8 = 8;

/// Timer dell'AICA: contatore a 8 bit e divisore (Flycast, AicaTimer).
#[derive(Clone, Copy)]
pub struct Timer {
    pub count: u8,
    pub md: u8,
    pub step: u32,
}

impl Timer {
    fn new() -> Timer {
        Timer { count: 0, md: 0, step: 1 }
    }
}

/// Per-channel timing and envelope state (64 AICA channels).
/// Derived from bwalsh321/dc-recomp (`src/aica/aica.cpp`, GPL-2.0).
#[derive(Clone, Copy)]
pub struct Channel {
    pub active: bool,
    pub looped: bool,
    pub state: u8,
    pub pos: u32,
    pub frac: u32,
    pub eg: i32,
    /// Yamaha ADPCM decoder state: last decoded sample and step size.
    adpcm_sample: i32,
    adpcm_quant: i32,
    /// Next ADPCM nibble index to decode.
    adpcm_next: u32,
    /// Decoder state captured when decoding reached the loop start.
    adpcm_loop: Option<(i32, i32)>,
}

impl Channel {
    fn new() -> Channel {
        Channel {
            active: false,
            looped: false,
            state: 3,
            pos: 0,
            frac: 0,
            eg: 0x3FF << 16,
            adpcm_sample: 0,
            adpcm_quant: ADPCM_QUANT_MIN,
            adpcm_next: 0,
            adpcm_loop: None,
        }
    }

    fn keyed_on() -> Channel {
        Channel {
            active: true,
            state: 0,
            eg: 0x280 << 16,
            ..Channel::new()
        }
    }
}

/// Yamaha ADPCM tables (MAME `aica.cpp`, `DecodeADPCM`; same as Flycast).
const ADPCM_QUANT_MIN: i32 = 0x7F;
const ADPCM_QUANT_MAX: i32 = 0x6000;
const ADPCM_SCALE: [i32; 8] = [230, 230, 230, 230, 307, 409, 512, 614];
const ADPCM_DIFF: [i32; 16] = [1, 3, 5, 7, 9, 11, 13, 15, -1, -3, -5, -7, -9, -11, -13, -15];

/// One step of the AICA 4-bit ADPCM decoder.
fn adpcm_step(sample: &mut i32, quant: &mut i32, nibble: u8) {
    let x = *quant * ADPCM_DIFF[(nibble & 15) as usize];
    let x = *sample + ((x + ((x as u32) >> 29) as i32) >> 3);
    *sample = x.clamp(-32768, 32767);
    *quant = ((*quant * ADPCM_SCALE[(nibble & 7) as usize]) >> 8).clamp(ADPCM_QUANT_MIN, ADPCM_QUANT_MAX);
}

/// Wave memory is 2 MB; the AICA wraps addresses inside it.
const WAVE_MASK: usize = 0x1F_FFFF;

/// Default host output queue: one second of interleaved stereo samples.
pub const OUT_CAP_DEFAULT: usize = 44_100 * 2;

pub struct Aica {
    /// Finestra grezza dei registri (32 KB).
    pub reg: [u8; REG_SIZE],
    pub timers: [Timer; 3],
    pub channels: [Channel; 64],
    keyed: [bool; 64],
    decay_step: [u32; 64],
    attack_coef: [u32; 64],
    /// Attenuation curve: `att_lut[i] = 2^(-i/64)` (0.094 dB per step).
    att_lut: Vec<f32>,
    /// Interleaved stereo i16 samples at 44.1 kHz, drained by the host.
    pub out: Vec<i16>,
    /// Maximum `out` length before the oldest half is dropped.
    pub out_cap: usize,
    /// Non-silent stereo frames produced since boot (diagnostics).
    pub audible_samples: u64,
    pub key_ons: u64,
    /// L'ARM7 ha un interrupt AICA in attesa.
    pub arm_interrupt: bool,
    /// Livello dell'interrupt per l'ARM7 (registro L).
    pub arm_level: u8,
    /// Il DMA interno e' stato richiesto.
    pub dma_pending: bool,
    /// Reset dell'ARM7 richiesti dal guest.
    pub arm_resets: u64,
    /// L'ARM7 e' tenuto in reset dal guest (ARMRST bit 0).
    pub arm_hold: bool,
}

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
