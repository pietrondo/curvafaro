use crate::dc::mem::Memory;

/// Vettore del FIQ dell'ARM7.
const FIQ_VECTOR: u32 = 0x0000_001C;

/// Fixed-size 64-entry ring buffer of recent ARM7 PCs (zero heap churn).
#[derive(Clone)]
pub struct ArmPcRing {
    buf: [u32; 64],
    head: usize,
    len: usize,
}

impl ArmPcRing {
    pub fn new() -> Self {
        Self { buf: [0; 64], head: 0, len: 0 }
    }

    #[inline(always)]
    pub fn push(&mut self, pc: u32) {
        self.buf[self.head] = pc;
        self.head = (self.head + 1) & 63;
        if self.len < 64 {
            self.len += 1;
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        let start = if self.len < 64 { 0 } else { self.head };
        (0..self.len).map(move |i| self.buf[(start + i) & 63])
    }
}

pub struct Arm7 {
    /// Registri generali.
    pub r: [u32; 16],
    /// Flag N, Z, C, V (bit 31, 30, 29, 28).
    pub flags: u32,
    /// Interrupt veloci mascherati (bit 6 del CPSR).
    pub fiq_masked: bool,
    /// Interrupt normali mascherati (bit 7 del CPSR).
    pub irq_masked: bool,
    /// Program counter.
    pub pc: u32,
    /// L'ARM7 e' attivo: lo attiva il guest scrivendo ARMRST.
    pub enabled: bool,
    /// Istruzioni eseguite.
    pub instructions: u64,
    /// Istruzioni non riconosciute.
    pub undefined: u64,
    /// FIQ presi.
    pub fiqs: u64,
    /// Ultimo program counter eseguito.
    pub last_pc: u32,
    /// Istruzioni eseguite dall'ultimo campione audio.
    pub since_sample: u32,
    /// Istogramma dei PC: dice dove l'ARM7 passa il tempo.
    pub pc_hist: std::collections::BTreeMap<u32, u64>,
    /// Ultimi PC eseguiti: mostrano il cammino che porta fuori strada.
    pub pc_ring: ArmPcRing,
    /// CPSR salvato dall'ultima eccezione (FIQ): serve al ritorno.
    pub spsr: u32,
    /// Banco dei registri dell'altra modalita' (user/SVC <-> FIQ).
    bank: [u32; 16],
    /// Modalita' corrente del processore (0x13 = user, 0x11 = FIQ).
    mode: u32,
    /// Traccia delle prime istruzioni (SEGAGT_ARM7_TRACE).
    pub trace: bool,
    /// Istruzioni tracciate dall'ultimo reset.
    pub trace_count: u64,
    /// Quante istruzioni stampare per reset (SEGAGT_ARM7_TRACE=<n>).
    pub trace_limit: u64,
}

