impl Cpu {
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

}
