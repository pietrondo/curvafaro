//! Stato della CPU SH-4 ed esecuzione di una istruzione per volta.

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

    fn exec(&mut self, insn: &Insn) -> Flow {
        let (n, m, d) = (insn.n as usize, insn.m as usize, insn.d);
        macro_rules! r {
            ($i:expr) => {
                self.r[$i]
            };
        }
        match insn.op {
            // ---- trasferimenti ----
            Op::MovBStoreRn => self.mem.write8(r!(n), r!(m) as u8),
            Op::MovWStoreRn => self.mem.write16(r!(n), r!(m) as u16),
            Op::MovLStoreRn => self.mem.write32(r!(n), r!(m)),
            Op::MovBStoreDec => {
                let a = r!(n).wrapping_sub(1);
                self.r[n] = a;
                self.mem.write8(a, r!(m) as u8);
            }
            Op::MovWStoreDec => {
                let a = r!(n).wrapping_sub(2);
                self.r[n] = a;
                self.mem.write16(a, r!(m) as u16);
            }
            Op::MovLStoreDec => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, r!(m));
            }
            Op::MovBLoadRn => self.r[n] = self.mem.read8(r!(m)) as i8 as i32 as u32,
            Op::MovWLoadRn => self.r[n] = self.mem.read16(r!(m)) as i16 as i32 as u32,
            Op::MovLLoadRn => self.r[n] = self.mem.read32(r!(m)),
            Op::MovBLoadInc => {
                let a = r!(m);
                self.r[n] = self.mem.read8(a) as i8 as i32 as u32;
                if n != m {
                    self.r[m] = a.wrapping_add(1);
                }
            }
            Op::MovWLoadInc => {
                let a = r!(m);
                self.r[n] = self.mem.read16(a) as i16 as i32 as u32;
                if n != m {
                    self.r[m] = a.wrapping_add(2);
                }
            }
            Op::MovLLoadInc => {
                let a = r!(m);
                self.r[n] = self.mem.read32(a);
                if n != m {
                    self.r[m] = a.wrapping_add(4);
                }
            }
            Op::MovBStoreR0 => self.mem.write8(r!(n).wrapping_add(r!(0)), r!(m) as u8),
            Op::MovWStoreR0 => self.mem.write16(r!(n).wrapping_add(r!(0)), r!(m) as u16),
            Op::MovLStoreR0 => self.mem.write32(r!(n).wrapping_add(r!(0)), r!(m)),
            Op::MovBLoadR0 => self.r[n] = self.mem.read8(r!(m).wrapping_add(r!(0))) as i8 as i32 as u32,
            Op::MovWLoadR0 => self.r[n] = self.mem.read16(r!(m).wrapping_add(r!(0))) as i16 as i32 as u32,
            Op::MovLLoadR0 => self.r[n] = self.mem.read32(r!(m).wrapping_add(r!(0))),
            Op::MovLStoreDisp => self.mem.write32(r!(n).wrapping_add(d as u32), r!(m)),
            Op::MovLLoadDisp => self.r[n] = self.mem.read32(r!(m).wrapping_add(d as u32)),
            Op::MovBStoreDispR0 => self.mem.write8(r!(m).wrapping_add(d as u32), r!(0) as u8),
            Op::MovWStoreDispR0 => self.mem.write16(r!(m).wrapping_add(d as u32), r!(0) as u16),
            Op::MovBLoadDispR0 => self.r[0] = self.mem.read8(r!(m).wrapping_add(d as u32)) as i8 as i32 as u32,
            Op::MovWLoadDispR0 => self.r[0] = self.mem.read16(r!(m).wrapping_add(d as u32)) as i16 as i32 as u32,
            Op::MovBStoreGbr => self.mem.write8(self.gbr.wrapping_add(d as u32), r!(0) as u8),
            Op::MovWStoreGbr => self.mem.write16(self.gbr.wrapping_add(d as u32), r!(0) as u16),
            Op::MovLStoreGbr => self.mem.write32(self.gbr.wrapping_add(d as u32), r!(0)),
            Op::MovBLoadGbr => self.r[0] = self.mem.read8(self.gbr.wrapping_add(d as u32)) as i8 as i32 as u32,
            Op::MovWLoadGbr => self.r[0] = self.mem.read16(self.gbr.wrapping_add(d as u32)) as i16 as i32 as u32,
            Op::MovLLoadGbr => self.r[0] = self.mem.read32(self.gbr.wrapping_add(d as u32)),
            Op::MovWLoadPc => self.r[n] = self.mem.read16(d as u32) as i16 as i32 as u32,
            Op::MovLLoadPc => self.r[n] = self.mem.read32(d as u32),
            Op::MovA => self.r[0] = d as u32,
            Op::MovImm => self.r[n] = d as u32,
            Op::MovReg => self.r[n] = r!(m),
            // ---- aritmetica ----
            Op::Add => self.r[n] = r!(n).wrapping_add(r!(m)),
            Op::AddImm => self.r[n] = r!(n).wrapping_add(d as u32),
            Op::Addc => {
                let (a, b, t) = (r!(n), r!(m), self.t() as u32);
                let sum = a as u64 + b as u64 + t as u64;
                self.r[n] = sum as u32;
                self.set_t(sum > 0xFFFF_FFFF);
            }
            Op::Addv => {
                let (a, b) = (r!(n) as i32, r!(m) as i32);
                let s = a.wrapping_add(b);
                self.set_t(((a ^ s) & (b ^ s)) < 0);
                self.r[n] = s as u32;
            }
            Op::Sub => self.r[n] = r!(n).wrapping_sub(r!(m)),
            Op::Subc => {
                let (a, b, t) = (r!(n), r!(m), self.t() as u32);
                let diff = (a as u64).wrapping_sub(b as u64 + t as u64);
                self.r[n] = diff as u32;
                self.set_t(diff > 0xFFFF_FFFF);
            }
            Op::Subv => {
                let (a, b) = (r!(n) as i32, r!(m) as i32);
                let s = a.wrapping_sub(b);
                self.set_t(((a ^ b) & (a ^ s)) < 0);
                self.r[n] = s as u32;
            }
            Op::Neg => self.r[n] = (r!(m) as i32).wrapping_neg() as u32,
            Op::Negc => {
                let (b, t) = (r!(m), self.t() as u32);
                let diff = (0u64).wrapping_sub(b as u64 + t as u64);
                self.r[n] = diff as u32;
                self.set_t(diff > 0xFFFF_FFFF);
            }
            Op::Not => self.r[n] = !r!(m),
            Op::And => self.r[n] = r!(n) & r!(m),
            Op::AndImm => self.r[0] &= d as u32,
            Op::Or => self.r[n] = r!(n) | r!(m),
            Op::OrImm => self.r[0] |= d as u32,
            Op::Xor => self.r[n] = r!(n) ^ r!(m),
            Op::XorImm => self.r[0] ^= d as u32,
            Op::Tst => self.set_t((r!(n) & r!(m)) == 0),
            Op::TstImm => self.set_t((r!(0) & d as u32) == 0),
            Op::AndB => {
                let a = self.gbr.wrapping_add(r!(0));
                let v = self.mem.read8(a);
                self.mem.write8(a, v & d as u8);
            }
            Op::OrB => {
                let a = self.gbr.wrapping_add(r!(0));
                let v = self.mem.read8(a);
                self.mem.write8(a, v | d as u8);
            }
            Op::XorB => {
                let a = self.gbr.wrapping_add(r!(0));
                let v = self.mem.read8(a);
                self.mem.write8(a, v ^ d as u8);
            }
            Op::TstB => {
                let a = self.gbr.wrapping_add(r!(0));
                let v = self.mem.read8(a);
                self.set_t((v & d as u8) == 0);
            }
            Op::Extsb => self.r[n] = r!(m) as u8 as i8 as i32 as u32,
            Op::Extsw => self.r[n] = r!(m) as u16 as i16 as i32 as u32,
            Op::Extub => self.r[n] = r!(m) & 0xFF,
            Op::Extuw => self.r[n] = r!(m) & 0xFFFF,
            Op::SwapB => {
                let v = r!(m);
                self.r[n] = (v & 0xFFFF_0000) | ((v & 0x00FF) << 8) | ((v >> 8) & 0x00FF);
            }
            Op::SwapW => self.r[n] = r!(m).rotate_left(16),
            Op::Xtrct => self.r[n] = (r!(m) << 16) | (r!(n) >> 16),
            Op::MulL => self.macl = r!(n).wrapping_mul(r!(m)),
            Op::MulsW => self.macl = ((r!(n) as i16 as i32).wrapping_mul(r!(m) as i16 as i32)) as u32,
            Op::MuluW => self.macl = (r!(n) as u16 as u32).wrapping_mul(r!(m) as u16 as u32),
            Op::DmulsL => {
                let p = (r!(n) as i32 as i64).wrapping_mul(r!(m) as i32 as i64) as u64;
                self.mach = (p >> 32) as u32;
                self.macl = p as u32;
            }
            Op::DmuluL => {
                let p = (r!(n) as u64).wrapping_mul(r!(m) as u64);
                self.mach = (p >> 32) as u32;
                self.macl = p as u32;
            }
            Op::MacL => {
                let a = self.mem.read32(r!(m)) as i32 as i64;
                let b = self.mem.read32(r!(n)) as i32 as i64;
                let mac = ((self.mach as u64) << 32 | self.macl as u64) as i64;
                let sum = mac.wrapping_add(a.wrapping_mul(b)) as u64;
                self.mach = (sum >> 32) as u32;
                self.macl = sum as u32;
                self.r[m] = r!(m).wrapping_add(4);
                self.r[n] = r!(n).wrapping_add(4);
            }
            Op::MacW => {
                let a = self.mem.read16(r!(m)) as i16 as i64;
                let b = self.mem.read16(r!(n)) as i16 as i64;
                let mac = ((self.mach as u64) << 32 | self.macl as u64) as i64;
                let sum = mac.wrapping_add(a.wrapping_mul(b)) as u64;
                self.mach = (sum >> 32) as u32;
                self.macl = sum as u32;
                self.r[m] = r!(m).wrapping_add(2);
                self.r[n] = r!(n).wrapping_add(2);
            }
            Op::Div0s => {
                let q = r!(n) & 0x8000_0000 != 0;
                let mf = r!(m) & 0x8000_0000 != 0;
                self.set_q(q);
                self.set_m(mf);
                self.set_t(mf != q);
            }
            Op::Div0u => {
                self.set_m(false);
                self.set_q(false);
                self.set_t(false);
            }
            Op::Div1 => self.div1(m, n),
            // ---- scorrimenti ----
            Op::Shll => {
                let v = r!(n);
                self.set_t(v & 0x8000_0000 != 0);
                self.r[n] = v << 1;
            }
            Op::Shlr => {
                let v = r!(n);
                self.set_t(v & 1 != 0);
                self.r[n] = v >> 1;
            }
            Op::Shll2 => self.r[n] <<= 2,
            Op::Shlr2 => self.r[n] >>= 2,
            Op::Shll8 => self.r[n] <<= 8,
            Op::Shlr8 => self.r[n] >>= 8,
            Op::Shll16 => self.r[n] <<= 16,
            Op::Shlr16 => self.r[n] >>= 16,
            Op::Shal => {
                let v = r!(n);
                self.set_t(v & 0x8000_0000 != 0);
                self.r[n] = v << 1;
            }
            Op::Shar => {
                let v = r!(n);
                self.set_t(v & 1 != 0);
                self.r[n] = ((v as i32) >> 1) as u32;
            }
            Op::Rotl => {
                let v = r!(n);
                self.set_t(v & 0x8000_0000 != 0);
                self.r[n] = v.rotate_left(1);
            }
            Op::Rotr => {
                let v = r!(n);
                self.set_t(v & 1 != 0);
                self.r[n] = v.rotate_right(1);
            }
            Op::Rotcl => {
                let carry = r!(n) & 0x8000_0000 != 0;
                self.r[n] = (r!(n) << 1) | self.t() as u32;
                self.set_t(carry);
            }
            Op::Rotcr => {
                let carry = r!(n) & 1 != 0;
                self.r[n] = (r!(n) >> 1) | ((self.t() as u32) << 31);
                self.set_t(carry);
            }
            Op::Shad => {
                let s = r!(m) as i32;
                let amt = r!(m) & 0x1F;
                self.r[n] = if s >= 0 {
                    r!(n) << amt
                } else if amt == 0 {
                    if (r!(n) as i32) < 0 { 0xFFFF_FFFF } else { 0 }
                } else {
                    ((r!(n) as i32) >> (32 - amt)) as u32
                };
            }
            Op::Shld => {
                let s = r!(m) as i32;
                let amt = r!(m) & 0x1F;
                self.r[n] = if s >= 0 {
                    r!(n) << amt
                } else if amt == 0 {
                    0
                } else {
                    r!(n) >> (32 - amt)
                };
            }
            // ---- confronti ----
            Op::CmpEq => self.set_t(r!(n) == r!(m)),
            Op::CmpGe => self.set_t((r!(n) as i32) >= (r!(m) as i32)),
            Op::CmpGt => self.set_t((r!(n) as i32) > (r!(m) as i32)),
            Op::CmpHi => self.set_t(r!(n) > r!(m)),
            Op::CmpHs => self.set_t(r!(n) >= r!(m)),
            Op::CmpStr => {
                let x = r!(n) ^ r!(m);
                let t = ((x & 0xFF00_0000) == 0) as u32
                    | (((x & 0x00FF_0000) == 0) as u32) << 1
                    | (((x & 0x0000_FF00) == 0) as u32) << 2
                    | (((x & 0x0000_00FF) == 0) as u32) << 3;
                self.set_t(t != 0);
            }
            Op::CmpEqImm => self.set_t(r!(0) == d as u32),
            Op::CmpPl => self.set_t((r!(n) as i32) > 0),
            Op::CmpPz => self.set_t((r!(n) as i32) >= 0),
            Op::Dt => {
                let v = r!(n).wrapping_sub(1);
                self.r[n] = v;
                self.set_t(v == 0);
            }
            Op::Tas => self.aot_tas(n),
            // ---- salti ----
            Op::Bra => return Flow::Branch(d as u32),
            Op::Bsr => {
                self.pr = insn_pc_plus_4(insn, self.pc);
                return Flow::Branch(d as u32);
            }
            Op::Bt => {
                if self.t() {
                    return Flow::Branch(d as u32);
                }
            }
            Op::Bf => {
                if !self.t() {
                    return Flow::Branch(d as u32);
                }
            }
            Op::BtS => {
                if self.t() {
                    return Flow::Branch(d as u32);
                }
            }
            Op::BfS => {
                if !self.t() {
                    return Flow::Branch(d as u32);
                }
            }
            Op::Jmp => return Flow::Branch(r!(n)),
            Op::Jsr => {
                self.pr = insn_pc_plus_4(insn, self.pc);
                return Flow::Branch(r!(n));
            }
            Op::Braf => return Flow::Branch(self.pc.wrapping_add(2).wrapping_add(r!(n))),
            Op::Bsrf => {
                self.pr = insn_pc_plus_4(insn, self.pc);
                return Flow::Branch(self.pc.wrapping_add(2).wrapping_add(r!(n)));
            }
            Op::Rts => return Flow::Branch(self.pr),
            Op::Rte => {
                let t = self.spc;
                self.sr = self.ssr;
                self.mem.on_rte();
                return Flow::Branch(t);
            }
            // ---- sistema ----
            Op::LdcSr => self.sr = r!(n),
            Op::LdcGbr => self.gbr = r!(n),
            Op::LdcVbr => self.vbr = r!(n),
            Op::LdcSsr => self.ssr = r!(n),
            Op::LdcSpc => self.spc = r!(n),
            Op::LdcDbr => self.dbr = r!(n),
            Op::LdcLSr => {
                let a = r!(n);
                self.sr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdcLGbr => {
                let a = r!(n);
                self.gbr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdcLVbr => {
                let a = r!(n);
                self.vbr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdcLSsr => {
                let a = r!(n);
                self.ssr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdcLSpc => {
                let a = r!(n);
                self.spc = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdcLSgr => {
                let a = r!(n);
                self.sgr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdcLDbr => {
                let a = r!(n);
                self.dbr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::StsLDbr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.dbr);
            }
            Op::LdsLDbr => {
                let a = r!(n);
                self.dbr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::StcBank => self.r[n] = self.bank[(m as usize).wrapping_sub(8) & 7],
            Op::StcLBank => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                let v = self.bank[(m as usize).wrapping_sub(8) & 7];
                self.mem.write32(a, v);
            }
            Op::LdcBank => self.bank[(m as usize).wrapping_sub(8) & 7] = r!(n),
            Op::LdcLBank => {
                let a = r!(n);
                let v = self.mem.read32(a);
                self.bank[(m as usize).wrapping_sub(8) & 7] = v;
                self.r[n] = a.wrapping_add(4);
            }
            Op::StcSr => self.r[n] = self.sr,
            Op::StcGbr => self.r[n] = self.gbr,
            Op::StcVbr => self.r[n] = self.vbr,
            Op::StcSsr => self.r[n] = self.ssr,
            Op::StcSpc => self.r[n] = self.spc,
            Op::StcSgr => self.r[n] = self.sgr,
            Op::StcDbr => self.r[n] = self.dbr,
            Op::StcLSr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.sr);
            }
            Op::StcLGbr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.gbr);
            }
            Op::StcLVbr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.vbr);
            }
            Op::StcLSsr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.ssr);
            }
            Op::StcLSpc => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.spc);
            }
            Op::StcLSgr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.sgr);
            }
            Op::StcLBank => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, 0);
            }
            Op::LdsMach => self.mach = r!(n),
            Op::LdsMacl => self.macl = r!(n),
            Op::LdsPr => self.pr = r!(n),
            Op::LdsFpul => self.fpul = r!(n),
            Op::LdsFpscr => self.fpscr = r!(n),
            Op::LdsLMach => {
                let a = r!(n);
                self.mach = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdsLMacl => {
                let a = r!(n);
                self.macl = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdsLPr => {
                let a = r!(n);
                self.pr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdsLFpul => {
                let a = r!(n);
                self.fpul = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::LdsLFpscr => {
                let a = r!(n);
                self.fpscr = self.mem.read32(a);
                self.r[n] = a.wrapping_add(4);
            }
            Op::StsMach => self.r[n] = self.mach,
            Op::StsMacl => self.r[n] = self.macl,
            Op::StsPr => self.r[n] = self.pr,
            Op::StsFpul => self.r[n] = self.fpul,
            Op::StsFpscr => self.r[n] = self.fpscr,
            Op::StsLMach => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.mach);
            }
            Op::StsLMacl => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.macl);
            }
            Op::StsLPr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.pr);
            }
            Op::StsLFpul => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.fpul);
            }
            Op::StsLFpscr => {
                let a = r!(n).wrapping_sub(4);
                self.r[n] = a;
                self.mem.write32(a, self.fpscr);
            }
            Op::Clrt => self.set_t(false),
            Op::Sett => self.set_t(true),
            Op::Clrs => self.sr &= !2,
            Op::Sets => self.sr |= 2,
            Op::Clrmac => {
                self.mach = 0;
                self.macl = 0;
            }
            Op::Movt => self.r[n] = self.t() as u32,
            Op::Movca => self.mem.write32(r!(n), r!(0)),
            Op::Movua => self.r[0] = self.mem.read32(r!(n)),
            Op::Trapa => return Flow::Branch(self.vbr.wrapping_add(d as u32 * 4)),
            Op::Pref => self.mem.pref(r!(n)),
            Op::Nop | Op::Sleep | Op::Ldtlb | Op::Synco | Op::Ocbi | Op::Ocbp
            | Op::Ocbwb | Op::Icbi => {}
            // ---- virgola mobile ----
            _ => return self.exec_fpu(insn),
        }
        Flow::Next
    }

    /// DIV1: un passo della divisione a 32 bit (semantica dalla specifica SLEIGH).
    pub fn div1(&mut self, m: usize, n: usize) {
        let tmp2 = self.r[m];
        let mut rn = self.r[n];
        let old_q = self.q();
        let m_flag = self.m();
        self.set_q(rn & 0x8000_0000 != 0);
        rn = (rn << 1) | self.t() as u32;
        let tmp0 = rn;
        let tmp1: bool;
        if !old_q && !m_flag {
            rn = rn.wrapping_sub(tmp2);
            tmp1 = rn > tmp0;
            let q = self.q();
            self.set_q(if q { !tmp1 } else { tmp1 });
        } else if !old_q && m_flag {
            rn = rn.wrapping_add(tmp2);
            tmp1 = rn < tmp0;
            let q = self.q();
            self.set_q(if q { tmp1 } else { !tmp1 });
        } else if old_q && !m_flag {
            rn = rn.wrapping_add(tmp2);
            tmp1 = rn < tmp0;
            let q = self.q();
            self.set_q(if q { !tmp1 } else { tmp1 });
        } else {
            rn = rn.wrapping_sub(tmp2);
            tmp1 = rn > tmp0;
            let q = self.q();
            self.set_q(if q { tmp1 } else { !tmp1 });
        }
        let q = self.q();
        self.set_t(q == m_flag);
        self.r[n] = rn;
    }

    /// Le istruzioni in virgola mobile stanno in fpu.rs
    pub fn exec_fpu(&mut self, insn: &Insn) -> Flow {
        super::fpu::exec(self, insn)
    }

    /// Esegue una singola istruzione (usata dal codice tradotto per le
    /// istruzioni non ancora tradotte in linea).
    pub fn exec_insn(&mut self, insn: &Insn) -> Flow {
        self.exec(insn)
    }

    /// Calls only compiled AOT code; it never falls through to the interpreter.
    /// On failure, `aot_fault` and `pc` identify the first untranslated guest PC.
    pub fn call_target_aot(&mut self, target: u32, ret: u32) -> bool {
        if self.aot_fault.is_some() {
            return false;
        }
        // Yield to the existing host BIOS dispatcher at its trap range. This
        // is a runtime service, not guest instruction interpretation.
        if (super::bios::TRAP_BASE..super::bios::TRAP_BASE + 20).contains(&target) {
            self.pc = target;
            return false;
        }
        let (function, entry) = match self.aot_block(target) {
            Some(block) => block,
            None => {
                self.pc = target;
                self.aot_fault = Some(target);
                return false;
            }
        };
        self.pc = entry;
        self.mem.pc = entry;
        function(self);
        if self.aot_fault.is_some() {
            return false;
        }
        if self.pc != ret {
            let missing_pc = self.pc;
            self.aot_fault = Some(missing_pc);
            return false;
        }
        true
    }

    /// Diagnostic-only interpreter helper: uses translated code where present,
    /// then interprets until returning to `ret`.
    pub fn call_target(&mut self, target: u32, ret: u32) {
        let saved = self.pc;
        match lookup_aot(target) {
            Some(f) => f(self),
            None => self.pc = target,
        }
        if self.pc != ret {
            for _ in 0..50_000_000 {
                if self.pc == ret {
                    break;
                }
                self.step();
            }
        }
        self.pc = saved;
    }
}

/// Per BSR/JSR/BSRF il registro PR prende l'indirizzo dopo l'istruzione di ritardo.
fn insn_pc_plus_4(_insn: &Insn, pc_after: u32) -> u32 {
    // `pc_after` è già l'indirizzo dell'istruzione di ritardo + 2
    pc_after.wrapping_add(2)
}

#[cfg(test)]
mod interrupt_tests {
    use super::*;

    #[test]
    fn p2_code_alias_normalizes_to_p1_but_non_p2_addresses_do_not() {
        assert_eq!(p2_alias_to_p1(0xAC16_A090), Some(0x8C16_A090));
        assert_eq!(p2_alias_to_p1(0x8C16_A090), None);
        assert_eq!(p2_alias_to_p1(0x0C16_A090), None);
    }

    #[test]
    fn interrupt_obeys_bl_and_imask_and_enters_architectural_vector() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x8C012340;
        cpu.r[15] = 0x8C00F400;
        cpu.vbr = 0x8C000000;
        cpu.sr = 0x00000020; // IMASK=2 permits level 6.
        assert!(cpu.enter_interrupt(6));
        assert_eq!(cpu.intevt(), 0x320);
        assert_eq!(cpu.mem.read32(0xFF00_0028), 0x320);
        assert_eq!(cpu.pc, 0x8C000600);
        assert_eq!(cpu.spc, 0x8C012340);
        assert_eq!(cpu.ssr, 0x20);
        assert_eq!(cpu.sgr, 0x8C00F400);
        assert_ne!(cpu.sr & 0x10000000, 0);

        // Reproduce the guest's MOV.L @R1,R1 at the reported handler PC.
        // SH-4 encoding: 0110 nnnn mmmm 0010, with n=m=1 => 0x6112.
        cpu.pc = 0x8C000636;
        cpu.r[1] = CCN_INTEVT_ADDRESS;
        cpu.mem.write16(cpu.pc, 0x6112);
        cpu.step();
        assert_eq!(cpu.r[1], 0x320);
        assert_eq!(cpu.pc, 0x8C000638);
    }

    #[test]
    fn interrupt_is_not_delivered_when_bl_or_imask_blocks_it() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x1234;
        cpu.sr = 0x10000000;
        assert!(!cpu.enter_interrupt(6));
        assert_eq!(cpu.pc, 0x1234);
        assert_eq!(cpu.intevt(), 0);
        cpu.sr = 0x60; // IMASK=6 blocks level 6.
        assert!(!cpu.enter_interrupt(6));
        assert_eq!(cpu.pc, 0x1234);
        assert_eq!(cpu.intevt(), 0);
    }

    #[test]
    fn rte_restores_sr_and_spc_but_does_not_invent_sgr_stack_restore() {
        let mut cpu = Cpu::new();
        cpu.sr = 0x20;
        cpu.pc = 0x8C001000;
        cpu.r[15] = 0x8C00F400;
        assert!(cpu.enter_interrupt(6));
        cpu.r[15] = 0x8C00E000; // handler chose to use a different stack value.
        let insn = decode(0x002B, cpu.pc); // RTE
        let Flow::Branch(target) = cpu.exec(&insn) else { panic!("RTE must branch to SPC"); };
        cpu.pc = target;
        cpu.sync_bank();
        assert_eq!(cpu.sr, 0x20);
        assert_eq!(cpu.pc, 0x8C001000);
        assert_eq!(cpu.r[15], 0x8C00E000);
    }

    #[test]
    fn missing_aot_call_target_fails_without_interpreter_steps() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x8C010000;
        let before = cpu.steps;
        let target = 0xDEAD_BEEF;

        assert!(!cpu.call_target_aot(target, 0x8C010004));
        assert_eq!(cpu.steps, before);
        assert_eq!(cpu.pc, target);
        assert_eq!(cpu.aot_fault, Some(target));
    }

    #[test]
    fn sts_fpul_copies_system_register_to_encoded_gpr() {
        let mut cpu = Cpu::new();
        cpu.pc = 0x8C18_293C;
        cpu.fpul = 0x0000_00FF;
        cpu.r[3] = 0xDEAD_BEEF;
        cpu.mem.write16(cpu.pc, 0x035A); // STS FPUL,R3
        cpu.step();
        assert_eq!(cpu.r[3], 0x0000_00FF);
        assert_eq!(cpu.pc, 0x8C18_293E);
    }
}

#[cfg(test)]
mod div1_tests {
    use super::Cpu;

    #[test]
    fn div1_covers_q_m_t_transition_matrix_and_preserves_other_sr_bits() {
        let cases = [
            // old Q, M, T, Rn, Rm, expected Rn, Q, T
            (false, false, false, 0x0000_0000, 0x0000_0020, 0xFFFF_FFE0, true, false),
            (false, false, true, 0x0000_0001, 0x0000_0001, 0x0000_0002, false, true),
            (false, true, false, 0x7FFF_FFFF, 0x0000_0002, 0x0000_0000, false, false),
            (false, true, true, 0x0000_0001, 0x0000_0001, 0x0000_0004, true, true),
            (true, false, false, 0x7FFF_FFFF, 0x0000_0002, 0x0000_0000, true, false),
            (true, false, true, 0x0000_0001, 0x0000_0001, 0x0000_0004, false, true),
            (true, true, false, 0x8000_0000, 0x0000_0000, 0x0000_0000, false, false),
            (true, true, true, 0x8000_0000, 0x0000_0002, 0xFFFF_FFFF, true, true),
        ];

        for (old_q, m_flag, old_t, rn, rm, expected_rn, expected_q, expected_t) in cases {
            let mut cpu = Cpu::new();
            let preserved_sr = 0x4000_0020;
            cpu.sr = preserved_sr
                | (u32::from(old_q) << 8)
                | (u32::from(m_flag) << 9)
                | u32::from(old_t);
            cpu.r[3] = rn;
            cpu.r[0] = rm;

            cpu.div1(0, 3);

            assert_eq!(cpu.r[3], expected_rn, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.q(), expected_q, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.m(), m_flag, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.t(), expected_t, "old Q={old_q}, M={m_flag}, T={old_t}");
            assert_eq!(cpu.sr & !0x301, preserved_sr, "unrelated SR bits changed");
        }
    }
}

#[cfg(test)]
mod tas_tests {
    use super::Cpu;

    #[test]
    fn tas_sets_t_only_for_zero_byte_and_preserves_other_bits() {
        let mut cpu = Cpu::new();
        cpu.r[1] = 0x8C00_1000;

        cpu.mem.write8(0x8C00_1000, 0x01);
        cpu.aot_tas(1);
        assert!(!cpu.t());
        assert_eq!(cpu.mem.read8(0x8C00_1000), 0x81);

        cpu.mem.write8(0x8C00_1000, 0x00);
        cpu.aot_tas(1);
        assert!(cpu.t());
        assert_eq!(cpu.mem.read8(0x8C00_1000), 0x80);

        cpu.mem.write8(0x8C00_1000, 0x7F);
        cpu.aot_tas(1);
        assert!(!cpu.t());
        assert_eq!(cpu.mem.read8(0x8C00_1000), 0xFF);
    }
}

#[cfg(test)]
mod shift_tests {
    use super::Cpu;
    use crate::sh4::decode::decode;

    fn exec_raw(cpu: &mut Cpu, raw: u16) {
        let insn = decode(raw, cpu.pc);
        let _ = cpu.exec(&insn);
    }

    #[test]
    fn shift_and_rotate_by_one_update_t_flag() {
        let mut cpu = Cpu::new();

        // SHLL R0 (0x4000): MSB -> T
        cpu.r[0] = 0x8000_0001;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4000);
        assert_eq!(cpu.r[0], 0x0000_0002);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4000);
        assert_eq!(cpu.r[0], 0x0000_0004);
        assert!(!cpu.t());

        // SHLR R0 (0x4001): LSB -> T
        cpu.r[0] = 0x8000_0003;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4001);
        assert_eq!(cpu.r[0], 0x4000_0001);
        assert!(cpu.t());
        cpu.r[0] = 0x0000_0002;
        exec_raw(&mut cpu, 0x4001);
        assert_eq!(cpu.r[0], 0x0000_0001);
        assert!(!cpu.t());

        // SHAL R0 (0x4020): MSB -> T
        cpu.r[0] = 0x8000_0005;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4020);
        assert_eq!(cpu.r[0], 0x0000_000A);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4020);
        assert_eq!(cpu.r[0], 0x0000_0014);
        assert!(!cpu.t());

        // SHAR R0 (0x4021): LSB -> T, sign-extends
        cpu.r[0] = 0x8000_0003;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4021);
        assert_eq!(cpu.r[0], 0xC000_0001);
        assert!(cpu.t());
        cpu.r[0] = 0x8000_0002;
        exec_raw(&mut cpu, 0x4021);
        assert_eq!(cpu.r[0], 0xC000_0001);
        assert!(!cpu.t());

        // ROTL R0 (0x4004): MSB -> T & LSB
        cpu.r[0] = 0x8000_0000;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4004);
        assert_eq!(cpu.r[0], 0x0000_0001);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4004);
        assert_eq!(cpu.r[0], 0x0000_0002);
        assert!(!cpu.t());

        // ROTR R0 (0x4005): LSB -> T & MSB
        cpu.r[0] = 0x0000_0001;
        cpu.set_t(false);
        exec_raw(&mut cpu, 0x4005);
        assert_eq!(cpu.r[0], 0x8000_0000);
        assert!(cpu.t());
        exec_raw(&mut cpu, 0x4005);
        assert_eq!(cpu.r[0], 0x4000_0000);
        assert!(!cpu.t());
    }

    #[test]
    fn shad_and_shld_handle_positive_negative_and_minus_32() {
        let mut cpu = Cpu::new();

        // SHAD R0, R1 (0x401C)
        cpu.r[0] = 0x0000_0003;
        cpu.r[1] = 4;
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0x0000_0030);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-1i32) as u32;
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0xC000_0000);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-31i32) as u32;
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        cpu.r[0] = 0x8000_0001;
        cpu.r[1] = 0xFFFF_FFE0; // -32
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0xFFFF_FFFF);

        cpu.r[0] = 0x7FFF_FFFF;
        cpu.r[1] = 0xFFFF_FFE0; // -32
        exec_raw(&mut cpu, 0x401C);
        assert_eq!(cpu.r[0], 0);

        // SHLD R0, R1 (0x401D)
        cpu.r[0] = 0x0000_0003;
        cpu.r[1] = 4;
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0x0000_0030);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-1i32) as u32;
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0x4000_0000);

        cpu.r[0] = 0x8000_0000;
        cpu.r[1] = (-31i32) as u32;
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0x0000_0001);

        cpu.r[0] = 0x8000_0001;
        cpu.r[1] = 0xFFFF_FFE0; // -32
        exec_raw(&mut cpu, 0x401D);
        assert_eq!(cpu.r[0], 0);
    }

    #[test]
    fn signed_modulo_fixup_sequence_preserves_even_remainders() {
        // Reproduces SH-4 __smodsi3 tail at 0x8c0cad90:
        // div0s r0, r3; shar r3; div1 r0, r3
        // Before 0x8c0cad90, r3 holds the unadjusted negative remainder (rem - divisor).
        let divisor = 0x0007_1000u32;
        for rem in [0x0007_0800u32, 0x0000_0000u32, 0x0007_0801u32] {
            let mut cpu = Cpu::new();
            cpu.r[0] = divisor;
            cpu.r[3] = rem.wrapping_sub(divisor);
            cpu.set_t((rem & 1) == 0); // stale opposite T must be overwritten by SHAR
            exec_raw(&mut cpu, 0x2307); // DIV0S R0, R3
            exec_raw(&mut cpu, 0x4321); // SHAR R3
            exec_raw(&mut cpu, 0x3304); // DIV1 R0, R3
            assert_eq!(cpu.r[3], rem);
        }
    }

    #[test]
    fn swap_b_preserves_upper_half_and_bswap32_idiom_matches_sh4() {
        let mut cpu = Cpu::new();
        cpu.r[1] = 0x1234_5678;
        // SWAP.B R1, R2 (0x6218): only lower 16 bits swap bytes; upper 16 bits unchanged.
        exec_raw(&mut cpu, 0x6218);
        assert_eq!(cpu.r[2], 0x1234_7856);

        // Classic SH-4 32-bit byte-swap idiom (used by CRI Sofdec MPEG bitstream reader):
        // SWAP.B R12, R12; SWAP.W R12, R12; SWAP.B R12, R12
        cpu.r[12] = 0x1234_5678;
        exec_raw(&mut cpu, 0x6CC8); // SWAP.B R12, R12 -> 0x1234_7856
        assert_eq!(cpu.r[12], 0x1234_7856);
        exec_raw(&mut cpu, 0x6CC9); // SWAP.W R12, R12 -> 0x7856_1234
        assert_eq!(cpu.r[12], 0x7856_1234);
        exec_raw(&mut cpu, 0x6CC8); // SWAP.B R12, R12 -> 0x7856_3412
        assert_eq!(cpu.r[12], 0x7856_3412);
    }

    #[test]
    fn interpreter_pc_histogram_stays_bounded() {
        let mut cpu = Cpu::new();
        for addr in 0..4096u32 {
            cpu.pc_hist.insert(0x8C01_0000 + addr * 2, 1);
        }
        cpu.pc = 0x8C02_0000;
        cpu.mem.write16(cpu.pc, 0x0009); // nop
        cpu.steps = 63;
        cpu.step();
        assert_eq!(cpu.pc_hist.len(), 4096);
    }
}
