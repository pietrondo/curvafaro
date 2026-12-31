use super::mem::{Memory, CCN_INTEVT_ADDRESS};
use std::sync::OnceLock;
use crate::sh4::{decode, Insn, Op};

static AOT_LOOKUP: OnceLock<fn(u32) -> Option<fn(&mut Cpu)>> = OnceLock::new();

/// Registers the compiled AOT dispatch table (`gen::lookup`) at startup so
/// `segagt-core` can be compiled as a standalone crate decoupled from `gen`.
pub fn register_aot_lookup(f: fn(u32) -> Option<fn(&mut Cpu)>) {
    let _ = AOT_LOOKUP.set(f);
}

#[inline(always)]
fn lookup_aot(addr: u32) -> Option<fn(&mut Cpu)> {
    #[cfg(feature = "split-gen")]
    {
        AOT_LOOKUP.get().and_then(|f| f(addr))
    }
    #[cfg(not(feature = "split-gen"))]
    {
        if let Some(f) = AOT_LOOKUP.get() {
            f(addr)
        } else {
            crate::gen::lookup(addr)
        }
    }
}

pub struct Cpu {
    pub r: [u32; 16],
    pub pr: u32,
    pub pc: u32,
    pub sr: u32,
    pub gbr: u32,
    pub vbr: u32,
    pub ssr: u32,
    pub spc: u32,
    pub sgr: u32,
    pub dbr: u32,
    pub mach: u32,
    pub macl: u32,
    pub fpul: u32,
    pub fpscr: u32,
    pub fr: [u32; 16],
    pub xf: [u32; 16],
    /// Banco di registri non attivo (R0_BANK..R7_BANK): il SH-4 ne ha due e
    /// passa al banco 1 su interrupt/eccezione (SR.RB).
    pub bank: [u32; 8],
    /// Valore corrente di SR.RB, per sapere quando scambiare i banchi.
    pub rb: bool,
    pub mem: Memory,
    pub steps: u64,
    /// Istruzioni che il decoder non riconosce: l'interprete le salta, quindi
    /// ogni contatore nonzero dice che il guest perde passi.
    pub unknown_insns: u64,
    /// Esecuzioni di 0011nnnnmmmm1111: su SH-4 e' il primo halfword delle
    /// istruzioni FPU (32 bit), che il decoder legge come ADDV.
    pub fpu_half_insns: u64,
    /// Primi campioni di istruzioni non riconosciute (indirizzo, parola).
    pub unknown_samples: Vec<(u32, u16)>,
    /// First untranslated guest PC reached by strict AOT calls.
    pub aot_fault: Option<u32>,
    /// Istogramma dei PC del guest: dice dove passa il tempo. Campionato
    /// ogni 64 istruzioni, quindi vale solo in modalita' interpretata.
    pub pc_hist: std::collections::HashMap<u32, u64>,
}

pub enum Flow {
    Next,
    Branch(u32),
}

fn p2_alias_to_p1(target: u32) -> Option<u32> {
    (0xAC00_0000..=0xACFF_FFFF)
        .contains(&target)
        .then(|| target.wrapping_sub(0x2000_0000))
}

impl Cpu {
    pub fn new() -> Cpu {
        Cpu {
            r: [0; 16],
            pr: 0,
            pc: 0,
            sr: 0xF0,
            gbr: 0,
            vbr: 0,
            ssr: 0,
            spc: 0,
            sgr: 0,
            dbr: 0,
            mach: 0,
            macl: 0,
            fpul: 0,
            fpscr: 0,
            fr: [0; 16],
            xf: [0; 16],
            bank: [0; 8],
            rb: false,
            mem: Memory::new(),
            steps: 0,
            unknown_insns: 0,
            fpu_half_insns: 0,
            unknown_samples: Vec::new(),
            aot_fault: None,
            pc_hist: std::collections::HashMap::new(),
        }
    }

    /// Direct O(1) AOT block lookup (no HashMap overhead).
    #[inline(always)]
    pub fn aot_block(&mut self, addr: u32) -> Option<(fn(&mut Cpu), u32)> {
        if let Some(function) = lookup_aot(addr) {
            return Some((function, addr));
        }
        p2_alias_to_p1(addr).and_then(|entry| lookup_aot(entry).map(|function| (function, entry)))
    }

    /// Scambia i banchi R0-R7 quando SR.RB cambia, come il SH-4: le
    /// istruzioni normali vedono sempre r[0..8] attivi.
    #[inline]
    pub fn sync_bank(&mut self) {
        let rb = self.sr & 0x2000_0000 != 0;
        if rb != self.rb {
            for i in 0..8 {
                std::mem::swap(&mut self.r[i], &mut self.bank[i]);
            }
            self.rb = rb;
        }
    }

    /// Accept a Holly IRL interrupt if SH-4 BL/IMASK permit it.
    /// `level` is the priority level and only IRL9/11/13 are modeled here.
    /// Returns false without changing state when masked or unsupported.
    pub fn enter_interrupt(&mut self, level: u8) -> bool {
        let event = match level {
            6 => 0x320,
            4 => 0x360,
            2 => 0x3A0,
            _ => return false,
        };
        self.enter_interrupt_event(level, event)
    }

    /// Accept an interrupt event with its SH-4 priority and INTEVT code.
    pub fn enter_interrupt_event(&mut self, level: u8, event: u32) -> bool {
        if level == 0 || level > 15 {
            return false;
        }
        if self.sr & 0x1000_0000 != 0 || level as u32 <= ((self.sr >> 4) & 0xF) {
            return false;
        }
        self.ssr = self.sr;
        self.spc = self.pc;
        self.sgr = self.r[15];
        // Keep the accepted event in the architectural P4 register bank so
        // the interrupt handler reads the same value through the guest bus.
        self.mem.write32(CCN_INTEVT_ADDRESS, event);
        // SH-4 Do_Interrupt raises BL/MD/RB and uses the architectural vector.
        self.sr |= 0x7000_0000;
        self.pc = self.vbr.wrapping_add(0x600);
        self.sync_bank();
        true
    }

    #[inline(always)]
    pub fn t(&self) -> bool {
        self.sr & 1 != 0
    }

    /// Reads the current SH-4 INTEVT value from its single bus-backed source.
    pub fn intevt(&self) -> u32 {
        self.mem.ccn_intevt()
    }
    #[inline(always)]
    pub fn set_t(&mut self, v: bool) {
        if v { self.sr |= 1 } else { self.sr &= !1 }
    }

    /// TAS.B: T is set only when the whole byte read is zero, then bit 7 is
    /// set without changing the other bits.
    #[inline]
    pub fn aot_tas(&mut self, n: usize) {
        let a = self.r[n];
        let v = self.mem.read8(a);
        self.set_t(v == 0);
        self.mem.write8(a, v | 0x80);
    }
    #[inline(always)]
    pub fn q(&self) -> bool {
        self.sr & 0x100 != 0
    }
    #[inline(always)]
    pub fn set_q(&mut self, v: bool) {
        if v { self.sr |= 0x100 } else { self.sr &= !0x100 }
    }
    #[inline(always)]
    pub fn m(&self) -> bool {
        self.sr & 0x200 != 0
    }
    #[inline(always)]
    pub fn set_m(&mut self, v: bool) {
        if v { self.sr |= 0x200 } else { self.sr &= !0x200 }
    }

    /// Esegue un'istruzione; se è un salto, esegue anche l'istruzione di ritardo.
    pub fn step(&mut self) {
        self.steps += 1;
        let pc = self.pc;
        // Un campione ogni 64 istruzioni: costo trascurabile, e il profilo
        // dei PC dice dove il guest passa il tempo.
        if self.steps & 0x3F == 0 && self.pc_hist.len() < 4096 {
            *self.pc_hist.entry(pc).or_insert(0) += 1;
        }
        self.mem.pc = pc;
        let word = self.mem.read16(pc);
        let insn = decode(word, pc);
        if insn.op == Op::Addv {
            self.fpu_half_insns += 1;
        }
        if insn.op == Op::Unknown {
            self.unknown_insns += 1;
            if self.unknown_samples.len() < 16 {
                self.unknown_samples.push((pc, word));
            }
        }
        self.pc = pc.wrapping_add(2);
        if let Flow::Branch(target) = self.exec(&insn) {
            if insn.op.is_delayed() {
                // l'istruzione di ritardo viene eseguita sempre, prima del salto
                let dpc = self.pc;
                let dword = self.mem.read16(dpc);
                let dinsn = decode(dword, dpc);
                self.pc = dpc.wrapping_add(2);
                let _ = self.exec(&dinsn);
            }
            self.pc = target;
        }
        self.sync_bank();
    }

}
