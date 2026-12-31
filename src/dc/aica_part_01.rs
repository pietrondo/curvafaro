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

