//! Decodificatore delle istruzioni SH-4 (16 bit, little endian).
//!
//! I pattern dei campi vengono dalla definizione del linguaggio SuperH4 di
//! Ghidra (SuperH4.sinc), che a sua volta cita il manuale Renesas SH-4:
//!   OP_0 = bit 12-15   OP_1 = bit 0-3    OP_2 = bit 8-15   OP_4 = bit 0-7
//!   OP_5 = bit 0-8     OP_8 = bit 0-9    N_0  = bit 8-11   M_0  = bit 4-7
//!   I_0  = bit 0-7 con segno   I_1 = bit 0-11 con segno   U_2 = bit 0-3

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    // trasferimenti, registro indiretto
    MovBStoreRn, MovWStoreRn, MovLStoreRn,
    MovBStoreDec, MovWStoreDec, MovLStoreDec,
    MovBLoadRn, MovWLoadRn, MovLLoadRn,
    MovBLoadInc, MovWLoadInc, MovLLoadInc,
    // indicizzati con R0
    MovBStoreR0, MovWStoreR0, MovLStoreR0,
    MovBLoadR0, MovWLoadR0, MovLLoadR0,
    // spostamento
    MovLStoreDisp, MovLLoadDisp,
    MovBStoreDispR0, MovWStoreDispR0, MovBLoadDispR0, MovWLoadDispR0,
    MovBStoreGbr, MovWStoreGbr, MovLStoreGbr,
    MovBLoadGbr, MovWLoadGbr, MovLLoadGbr,
    MovWLoadPc, MovLLoadPc, MovA,
    MovImm, MovReg,
    // aritmetica e logica
    Add, AddImm, Addc, Addv,
    Sub, Subc, Subv, Neg, Negc, Not,
    And, AndImm, AndB, Or, OrImm, OrB, Xor, XorImm, XorB,
    Tst, TstImm, TstB,
    Extsb, Extsw, Extub, Extuw, SwapB, SwapW, Xtrct,
    MulL, MulsW, MuluW, DmulsL, DmuluL, MacL, MacW,
    Div0s, Div0u, Div1,
    // scorrimenti e rotazioni
    Shll, Shlr, Shll2, Shlr2, Shll8, Shlr8, Shll16, Shlr16,
    Shal, Shar, Rotl, Rotr, Rotcl, Rotcr, Shad, Shld,
    // confronti
    CmpEq, CmpGe, CmpGt, CmpHi, CmpHs, CmpStr, CmpEqImm, CmpPl, CmpPz,
    Dt, Tas,
    // salti
    Bra, Bsr, Bt, Bf, BtS, BfS, Jmp, Jsr, Braf, Bsrf, Rts, Rte,
    // sistema
    LdcSr, LdcGbr, LdcVbr, LdcSsr, LdcSpc, LdcDbr, LdcBank,
    LdcLSr, LdcLGbr, LdcLVbr, LdcLSsr, LdcLSpc, LdcLSgr, LdcLDbr,
    StcSr, StcGbr, StcVbr, StcSsr, StcSpc, StcSgr, StcDbr, StcBank,
    StcLSr, StcLGbr, StcLVbr, StcLSsr, StcLSpc, StcLSgr, StcLBank, LdcLBank, StsLDbr, LdsLDbr,
    LdsMach, LdsMacl, LdsPr, LdsFpul, LdsFpscr,
    LdsLMach, LdsLMacl, LdsLPr, LdsLFpul, LdsLFpscr,
    StsMach, StsMacl, StsPr, StsFpul, StsFpscr,
    StsLMach, StsLMacl, StsLPr, StsLFpul, StsLFpscr,
    Clrt, Sett, Clrs, Sets, Clrmac, Nop, Sleep, Ldtlb, Synco,
    Pref, Ocbi, Ocbp, Ocbwb, Icbi, Movca, Movua, Trapa, Movt,
    // virgola mobile
    Fadd, Fsub, Fmul, Fdiv, FcmpEq, FcmpGt,
    FmovLoadRn, FmovLoadInc, FmovLoadR0,
    FmovStoreRn, FmovStoreDec, FmovStoreR0,
    FmovReg,
    Fldi0, Fldi1, Flds, Fsts, Float, Ftrc, Fneg, Fabs, Fsqrt, Fsrra,
    Fmac, Fipr, Ftrv, Fsca, Fcnvds, Fcnvsd,
    Frchg, Fschg, Fpchg,
    Unknown,
}

impl Op {
    /// Vero se l'istruzione usa un'istruzione di ritardo (delay slot).
    /// In SH-4 `bt` e `bf` saltano subito; `bt/s`, `bf/s`, `bra`, `bsr`,
    /// `jmp`, `jsr`, `braf`, `bsrf`, `rts` e `rte` hanno il delay slot.
    pub fn is_delayed(&self) -> bool {
        matches!(
            self,
            Op::Bra
                | Op::Bsr
                | Op::BtS
                | Op::BfS
                | Op::Jmp
                | Op::Jsr
                | Op::Braf
                | Op::Bsrf
                | Op::Rts
                | Op::Rte
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Insn {
    pub op: Op,
    pub n: u8,
    pub m: u8,
    /// Spostamento o immediato, già scalato come serve all'istruzione.
    pub d: i32,
    pub raw: u16,
}

impl Insn {
    fn new(op: Op, raw: u16) -> Insn {
        Insn { op, n: ((raw >> 8) & 0xF) as u8, m: ((raw >> 4) & 0xF) as u8, d: 0, raw }
    }
    fn with(op: Op, raw: u16, d: i32) -> Insn {
        let mut i = Insn::new(op, raw);
        i.d = d;
        i
    }
}

fn sign_extend(v: u32, bits: u32) -> i32 {
    let shift = 32 - bits;
    ((v << shift) as i32) >> shift
}

/// Decodifica una parola di 16 bit. `pc` è l'indirizzo dell'istruzione.
pub fn decode(raw: u16, pc: u32) -> Insn {
    let op0 = (raw >> 12) & 0xF;
    let op1 = raw & 0xF;
    let op2 = (raw >> 8) & 0xFF;
    let op4 = (raw & 0xFF) as u32;
    let n = ((raw >> 8) & 0xF) as u8;
    let m = ((raw >> 4) & 0xF) as u8;
    let i0 = sign_extend((raw & 0xFF) as u32, 8);
    let i1 = sign_extend((raw & 0xFFF) as u32, 12);
    let u0 = (raw & 0xFF) as i32;
    let u2 = (raw & 0xF) as i32;

    match op0 {
        0x0 => match op1 {
            0x4 => Insn::new(Op::MovBStoreR0, raw),
            0x5 => Insn::new(Op::MovWStoreR0, raw),
            0x6 => Insn::new(Op::MovLStoreR0, raw),
            0x7 => Insn::new(Op::MulL, raw),
            0xC => Insn::new(Op::MovBLoadR0, raw),
            0xD => Insn::new(Op::MovWLoadR0, raw),
            0xE => Insn::new(Op::MovLLoadR0, raw),
            0xF => Insn::new(Op::MacL, raw),
            _ => match op4 {
                0x02 => Insn::new(Op::StcSr, raw),
                0x12 => Insn::new(Op::StcGbr, raw),
                0x22 => Insn::new(Op::StcVbr, raw),
                0x32 => Insn::new(Op::StcSsr, raw),
                0x42 => Insn::new(Op::StcSpc, raw),
                0x3A => Insn::new(Op::StcSgr, raw),
                0xFA => Insn::new(Op::StcDbr, raw),
                // STC Rm_BANK,Rn : m = 8..15 seleziona R0_BANK..R7_BANK
                0x82..=0xF2 if (op4 & 0x0F) == 2 => Insn::new(Op::StcBank, raw),
                0x03 => Insn::new(Op::Bsrf, raw),
                0x23 => Insn::new(Op::Braf, raw),
                0x83 => Insn::new(Op::Pref, raw),
                0x93 => Insn::new(Op::Ocbi, raw),
                0xA3 => Insn::new(Op::Ocbp, raw),
                0xB3 => Insn::new(Op::Ocbwb, raw),
                0xE3 => Insn::new(Op::Icbi, raw),
                0xC3 => Insn::new(Op::Movca, raw),
                0x08 => Insn::new(Op::Clrt, raw),
                0x18 => Insn::new(Op::Sett, raw),
                0x28 => Insn::new(Op::Clrmac, raw),
                0x48 => Insn::new(Op::Clrs, raw),
                0x58 => Insn::new(Op::Sets, raw),
                0x09 => Insn::new(Op::Nop, raw),
                0x19 => Insn::new(Op::Div0u, raw),
                0x29 => Insn::new(Op::Movt, raw),
                0x0A => Insn::new(Op::StsMach, raw),
                0x1A => Insn::new(Op::StsMacl, raw),
                0x2A => Insn::new(Op::StsPr, raw),
                0x5A => Insn::new(Op::StsFpul, raw),
                0x6A => Insn::new(Op::StsFpscr, raw),
                0x0B => Insn::new(Op::Rts, raw),
                0x1B => Insn::new(Op::Sleep, raw),
                0x2B => Insn::new(Op::Rte, raw),
                0x38 => Insn::new(Op::Ldtlb, raw),
                0xAB => Insn::new(Op::Synco, raw),
                _ => Insn::new(Op::Unknown, raw),
            },
        },
        0x1 => Insn::with(Op::MovLStoreDisp, raw, u2 * 4),
        0x2 => match op1 {
            0x0 => Insn::new(Op::MovBStoreRn, raw),
            0x1 => Insn::new(Op::MovWStoreRn, raw),
            0x2 => Insn::new(Op::MovLStoreRn, raw),
            0x4 => Insn::new(Op::MovBStoreDec, raw),
            0x5 => Insn::new(Op::MovWStoreDec, raw),
            0x6 => Insn::new(Op::MovLStoreDec, raw),
            0x7 => Insn::new(Op::Div0s, raw),
            0x8 => Insn::new(Op::Tst, raw),
            0x9 => Insn::new(Op::And, raw),
            0xA => Insn::new(Op::Xor, raw),
            0xB => Insn::new(Op::Or, raw),
            0xC => Insn::new(Op::CmpStr, raw),
            0xD => Insn::new(Op::Xtrct, raw),
            0xE => Insn::new(Op::MuluW, raw),
            0xF => Insn::new(Op::MulsW, raw),
            _ => Insn::new(Op::Unknown, raw),
        },
        0x3 => match op1 {
            0x0 => Insn::new(Op::CmpEq, raw),
            0x2 => Insn::new(Op::CmpHs, raw),
            0x3 => Insn::new(Op::CmpGe, raw),
            0x4 => Insn::new(Op::Div1, raw),
            0x5 => Insn::new(Op::DmuluL, raw),
            0x6 => Insn::new(Op::CmpHi, raw),
            0x7 => Insn::new(Op::CmpGt, raw),
            0x8 => Insn::new(Op::Sub, raw),
            0xA => Insn::new(Op::Subc, raw),
            0xB => Insn::new(Op::Subv, raw),
            0xC => Insn::new(Op::Add, raw),
            0xD => Insn::new(Op::DmulsL, raw),
            0xE => Insn::new(Op::Addc, raw),
            0xF => Insn::new(Op::Addv, raw),
            _ => Insn::new(Op::Unknown, raw),
        },
        0x4 => match op1 {
            0xC => Insn::new(Op::Shad, raw),
            0xD => Insn::new(Op::Shld, raw),
            0xF => Insn::new(Op::MacW, raw),
            _ => match op4 {
                0x00 => Insn::new(Op::Shll, raw),
                0x01 => Insn::new(Op::Shlr, raw),
                0x02 => Insn::new(Op::StsLMach, raw),
                0x03 => Insn::new(Op::StcLSr, raw),
                0x04 => Insn::new(Op::Rotl, raw),
                0x05 => Insn::new(Op::Rotr, raw),
                0x06 => Insn::new(Op::LdsLMach, raw),
                0x07 => Insn::new(Op::LdcLSr, raw),
                0x08 => Insn::new(Op::Shll2, raw),
                0x09 => Insn::new(Op::Shlr2, raw),
                0x0A => Insn::new(Op::LdsMach, raw),
                0x0B => Insn::new(Op::Jsr, raw),
                0x0E => Insn::new(Op::LdcSr, raw),
                0x10 => Insn::new(Op::Dt, raw),
                0x11 => Insn::new(Op::CmpPz, raw),
                0x12 => Insn::new(Op::StsLMacl, raw),
                0x13 => Insn::new(Op::StcLGbr, raw),
                0x15 => Insn::new(Op::CmpPl, raw),
                0x16 => Insn::new(Op::LdsLMacl, raw),
                0x17 => Insn::new(Op::LdcLGbr, raw),
                0x18 => Insn::new(Op::Shll8, raw),
                0x19 => Insn::new(Op::Shlr8, raw),
                0x1A => Insn::new(Op::LdsMacl, raw),
                0x1B => Insn::new(Op::Tas, raw),
                0x1E => Insn::new(Op::LdcGbr, raw),
                0x20 => Insn::new(Op::Shal, raw),
                0x21 => Insn::new(Op::Shar, raw),
                0x22 => Insn::new(Op::StsLPr, raw),
                0x23 => Insn::new(Op::StcLVbr, raw),
                0x24 => Insn::new(Op::Rotcl, raw),
                0x25 => Insn::new(Op::Rotcr, raw),
                0x26 => Insn::new(Op::LdsLPr, raw),
                0x27 => Insn::new(Op::LdcLVbr, raw),
                0x28 => Insn::new(Op::Shll16, raw),
                0x29 => Insn::new(Op::Shlr16, raw),
                0x2A => Insn::new(Op::LdsPr, raw),
                0x2B => Insn::new(Op::Jmp, raw),
                0x2E => Insn::new(Op::LdcVbr, raw),
                0x32 => Insn::new(Op::StcLSgr, raw),
                0x33 => Insn::new(Op::StcLSsr, raw),
                0x36 => Insn::new(Op::LdcLSgr, raw),
                0x37 => Insn::new(Op::LdcLSsr, raw),
                0x3E => Insn::new(Op::LdcSsr, raw),
                0x43 => Insn::new(Op::StcLSpc, raw),
                0x47 => Insn::new(Op::LdcLSpc, raw),
                0x4E => Insn::new(Op::LdcSpc, raw),
                0x52 => Insn::new(Op::StsLFpul, raw),
                0x56 => Insn::new(Op::LdsLFpul, raw),
                0x5A => Insn::new(Op::LdsFpul, raw),
                0x62 => Insn::new(Op::StsLFpscr, raw),
                0x66 => Insn::new(Op::LdsLFpscr, raw),
                0x6A => Insn::new(Op::LdsFpscr, raw),
                0xA9 | 0xE9 => Insn::new(Op::Movua, raw),
                // STS.L DBR,@-Rn e LDS.L @Rn+,DBR: DBR usa 0xF2/0xF6,
                // non va confuso con i banchi (0x4n m3/0x4n m7).
                0xF2 => Insn::new(Op::StsLDbr, raw),
                0xF6 => Insn::new(Op::LdsLDbr, raw),
                // STC.L Rm_BANK,@-Rn
                0x83..=0xF3 if (op4 & 0x0F) == 3 => Insn::new(Op::StcLBank, raw),
                // LDC.L @Rn+,Rm_BANK
                0x87..=0xF7 if (op4 & 0x0F) == 7 => Insn::new(Op::LdcLBank, raw),
                // LDC Rn,Rm_BANK
                0x8E..=0xFE if (op4 & 0x0F) == 0xE => Insn::new(Op::LdcBank, raw),
                0xFA => Insn::new(Op::LdcDbr, raw),
                _ => Insn::new(Op::Unknown, raw),
            },
        },
        0x5 => Insn::with(Op::MovLLoadDisp, raw, u2 * 4),
        0x6 => match op1 {
            0x0 => Insn::new(Op::MovBLoadRn, raw),
            0x1 => Insn::new(Op::MovWLoadRn, raw),
            0x2 => Insn::new(Op::MovLLoadRn, raw),
            0x3 => Insn::new(Op::MovReg, raw),
            0x4 => Insn::new(Op::MovBLoadInc, raw),
            0x5 => Insn::new(Op::MovWLoadInc, raw),
            0x6 => Insn::new(Op::MovLLoadInc, raw),
            0x7 => Insn::new(Op::Not, raw),
            0x8 => Insn::new(Op::SwapB, raw),
            0x9 => Insn::new(Op::SwapW, raw),
            0xA => Insn::new(Op::Negc, raw),
            0xB => Insn::new(Op::Neg, raw),
            0xC => Insn::new(Op::Extub, raw),
            0xD => Insn::new(Op::Extuw, raw),
            0xE => Insn::new(Op::Extsb, raw),
            0xF => Insn::new(Op::Extsw, raw),
            _ => Insn::new(Op::Unknown, raw),
        },
        0x7 => Insn::with(Op::AddImm, raw, i0),
        0x8 => match op2 {
            0x80 => Insn::with(Op::MovBStoreDispR0, raw, u2),
            0x81 => Insn::with(Op::MovWStoreDispR0, raw, u2 * 2),
            0x84 => Insn::with(Op::MovBLoadDispR0, raw, u2),
            0x85 => Insn::with(Op::MovWLoadDispR0, raw, u2 * 2),
            0x88 => Insn::with(Op::CmpEqImm, raw, i0),
            0x89 => Insn::with(Op::Bt, raw, branch_target(pc, i0)),
            0x8B => Insn::with(Op::Bf, raw, branch_target(pc, i0)),
            0x8D => Insn::with(Op::BtS, raw, branch_target(pc, i0)),
            0x8F => Insn::with(Op::BfS, raw, branch_target(pc, i0)),
            _ => Insn::new(Op::Unknown, raw),
        },
        0x9 => Insn::with(Op::MovWLoadPc, raw, pc.wrapping_add(4) as i32 + u0 * 2),
        0xA => Insn::with(Op::Bra, raw, branch_target(pc, i1)),
        0xB => Insn::with(Op::Bsr, raw, branch_target(pc, i1)),
        0xC => match op2 {
            0xC0 => Insn::with(Op::MovBStoreGbr, raw, u0),
            0xC1 => Insn::with(Op::MovWStoreGbr, raw, u0 * 2),
            0xC2 => Insn::with(Op::MovLStoreGbr, raw, u0 * 4),
            0xC3 => Insn::with(Op::Trapa, raw, u0),
            0xC4 => Insn::with(Op::MovBLoadGbr, raw, u0),
            0xC5 => Insn::with(Op::MovWLoadGbr, raw, u0 * 2),
            0xC6 => Insn::with(Op::MovLLoadGbr, raw, u0 * 4),
            0xC7 => Insn::with(Op::MovA, raw, pc_relative(pc, u0 * 4)),
            0xC8 => Insn::with(Op::TstImm, raw, u0),
            0xC9 => Insn::with(Op::AndImm, raw, u0),
            0xCA => Insn::with(Op::XorImm, raw, u0),
            0xCB => Insn::with(Op::OrImm, raw, u0),
            0xCC => Insn::with(Op::TstB, raw, u0),
            0xCD => Insn::with(Op::AndB, raw, u0),
            0xCE => Insn::with(Op::XorB, raw, u0),
            0xCF => Insn::with(Op::OrB, raw, u0),
            _ => Insn::new(Op::Unknown, raw),
        },
        0xD => Insn::with(Op::MovLLoadPc, raw, pc_relative(pc, u0 * 4)),
        0xE => Insn::with(Op::MovImm, raw, i0),
        0xF => decode_fpu(raw, n, m, op1, op4),
        _ => Insn::new(Op::Unknown, raw),
    }
}

fn branch_target(pc: u32, disp: i32) -> i32 {
    (pc as i64 + (disp as i64) * 2 + 4) as i32
}

fn pc_relative(pc: u32, disp: i32) -> i32 {
    // l'indirizzo si allinea al word e somma 4
    ((pc as i64 + 4) & !3) as i32 + disp
}

fn decode_fpu(raw: u16, n: u8, m: u8, op1: u16, op4: u32) -> Insn {
    match op1 {
        0x0 => Insn::new(Op::Fadd, raw),
        0x1 => Insn::new(Op::Fsub, raw),
        0x2 => Insn::new(Op::Fmul, raw),
        0x3 => Insn::new(Op::Fdiv, raw),
        0x4 => Insn::new(Op::FcmpEq, raw),
        0x5 => Insn::new(Op::FcmpGt, raw),
        0x6 => Insn::new(Op::FmovLoadR0, raw),
        0x7 => Insn::new(Op::FmovStoreR0, raw),
        0x8 => Insn::new(Op::FmovLoadRn, raw),
        0x9 => Insn::new(Op::FmovLoadInc, raw),
        0xA => Insn::new(Op::FmovStoreRn, raw),
        0xB => Insn::new(Op::FmovStoreDec, raw),
        0xC => Insn::new(Op::FmovReg, raw),
        0xE => Insn::new(Op::Fmac, raw),
        _ => match op4 {
            0x0D => Insn::new(Op::Fsts, raw),
            0x1D => Insn::new(Op::Flds, raw),
            0x2D => Insn::new(Op::Float, raw),
            0x3D => Insn::new(Op::Ftrc, raw),
            0x4D => Insn::new(Op::Fneg, raw),
            0x5D => Insn::new(Op::Fabs, raw),
            0x6D => Insn::new(Op::Fsqrt, raw),
            0x7D => Insn::new(Op::Fsrra, raw),
            0x8D => Insn::new(Op::Fldi0, raw),
            0x9D => Insn::new(Op::Fldi1, raw),
            0xED => Insn::new(Op::Fipr, raw),
            0xBD => Insn::new(Op::Fcnvds, raw),
            0xAD => Insn::new(Op::Fcnvsd, raw),
            0xFD => match raw {
                0xFBFD => Insn::new(Op::Frchg, raw),
                0xF3FD => Insn::new(Op::Fschg, raw),
                0xF7FD => Insn::new(Op::Fpchg, raw),
                _ if raw & 0x01FF == 0x00FD => Insn::new(Op::Fsca, raw),
                _ if raw & 0x03FF == 0x01FD => Insn::new(Op::Ftrv, raw),
                _ => Insn::new(Op::Unknown, raw),
            },
            _ => {
                let _ = (n, m);
                Insn::new(Op::Unknown, raw)
            }
        },
    }
}

#[cfg(test)]
mod fpu_decode_tests {
    use super::*;

    #[test]
    fn decodes_fsca_ftrv_fschg_frchg_and_fpchg_distinctly() {
        // FSCA FPUL, DRn: 1111_nnn0_1111_1101 (even n in bits 11..8)
        for raw in [0xF0FDu16, 0xF2FD, 0xF4FD, 0xF6FD, 0xF8FD, 0xFAFD, 0xFCFD, 0xFEFD] {
            assert_eq!(decode(raw, 0x8C01_0000).op, Op::Fsca, "raw={raw:#06x}");
        }
        // FTRV XMTRX, FVn: 1111_nn01_1111_1101
        for raw in [0xF1FDu16, 0xF5FD, 0xF9FD, 0xFDFD] {
            assert_eq!(decode(raw, 0x8C01_0000).op, Op::Ftrv, "raw={raw:#06x}");
        }
        assert_eq!(decode(0xF3FD, 0x8C01_0000).op, Op::Fschg);
        assert_eq!(decode(0xF7FD, 0x8C01_0000).op, Op::Fpchg);
        assert_eq!(decode(0xFBFD, 0x8C01_0000).op, Op::Frchg);
        assert_eq!(decode(0xFFFD, 0x8C01_0000).op, Op::Unknown);
    }
}
