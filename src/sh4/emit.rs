//! Generatore di codice Rust dal codice SH-4: è il cuore della ricompilazione
//! statica. Le istruzioni più frequenti diventano codice nativo in linea, le
//! altre chiamano l'esecutore dell'interprete, così il risultato è sempre
//! corretto anche dove la traduzione non è ancora specializzata.

use super::decode::{Insn, Op};
use super::discover::{End, Function};

fn emit_insn(i: &Insn, pc: u32, account_step: bool, out: &mut String) {
    let _ = emit_insn_mode(i, pc, account_step, false, out);
}

/// True when the AOT emitter natively translates `op` (either as a block
/// terminator or as an inline instruction) without emitting an unconditional
/// `aot_fault`.
pub fn supports_op(op: Op, context_ops: bool) -> bool {
    if matches!(
        op,
        Op::Bra
            | Op::Bt
            | Op::BtS
            | Op::Bf
            | Op::BfS
            | Op::Bsr
            | Op::Jsr
            | Op::Jmp
            | Op::Braf
            | Op::Rts
            | Op::Rte
    ) {
        return true;
    }
    let mut scratch = String::new();
    emit_insn_mode(
        &Insn { op, n: 0, m: 0, d: 0, raw: 0 },
        0,
        false,
        context_ops,
        &mut scratch,
    )
}

fn emit_insn_mode(
    i: &Insn,
    pc: u32,
    account_step: bool,
    _context_ops: bool,
    out: &mut String,
) -> bool {
    let (n, m, d) = (i.n, i.m, i.d);
    // l'immediato come lo vede l'hardware: 32 bit senza segno
    let du = d as u32;
    let line = match i.op {
        Op::MovBLoadRn => format!("cpu.r[{n}] = cpu.mem.read8(cpu.r[{m}]) as i8 as i32 as u32;"),
        Op::MovBLoadDispR0 => format!(
            "cpu.r[0] = cpu.mem.read8(cpu.r[{m}].wrapping_add({du:#x}u32)) as i8 as i32 as u32;"
        ),
        Op::MovWLoadDispR0 => format!(
            "cpu.r[0] = cpu.mem.read16(cpu.r[{m}].wrapping_add({du:#x}u32)) as i16 as i32 as u32;"
        ),
        Op::MovBLoadInc => {
            let load = format!("cpu.r[{n}] = cpu.mem.read8(cpu.r[{m}]) as i8 as i32 as u32;");
            if n == m { load } else { format!("{load} cpu.r[{m}] = cpu.r[{m}].wrapping_add(1);") }
        }
        Op::MovWLoadRn => format!("cpu.r[{n}] = cpu.mem.read16(cpu.r[{m}]) as i16 as i32 as u32;"),
        Op::MovWLoadInc => {
            let load = format!("cpu.r[{n}] = cpu.mem.read16(cpu.r[{m}]) as i16 as i32 as u32;");
            if n == m { load } else { format!("{load} cpu.r[{m}] = cpu.r[{m}].wrapping_add(2);") }
        }
        Op::MovLLoadRn => format!("cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}]);"),
        Op::MovBStoreRn => format!("cpu.mem.write8(cpu.r[{n}], cpu.r[{m}] as u8);"),
        Op::MovWStoreRn => format!("cpu.mem.write16(cpu.r[{n}], cpu.r[{m}] as u16);"),
        Op::MovLStoreRn => format!("cpu.mem.write32(cpu.r[{n}], cpu.r[{m}]);"),
        Op::MovBStoreR0 => format!(
            "cpu.mem.write8(cpu.r[{n}].wrapping_add(cpu.r[0]), cpu.r[{m}] as u8);"
        ),
        Op::MovWStoreR0 => format!(
            "cpu.mem.write16(cpu.r[{n}].wrapping_add(cpu.r[0]), cpu.r[{m}] as u16);"
        ),
        Op::MovLStoreR0 => format!(
            "cpu.mem.write32(cpu.r[{n}].wrapping_add(cpu.r[0]), cpu.r[{m}]);"
        ),
        Op::MovLLoadInc => {
            let load = format!("cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}]);");
            if n == m { load } else { format!("{load} cpu.r[{m}] = cpu.r[{m}].wrapping_add(4);") }
        }
        Op::MovLLoadR0 => format!(
            "cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}].wrapping_add(cpu.r[0]));"
        ),
        Op::MovWLoadR0 => format!(
            "cpu.r[{n}] = cpu.mem.read16(cpu.r[{m}].wrapping_add(cpu.r[0])) as i16 as i32 as u32;"
        ),
        Op::MovBLoadR0 => format!(
            "cpu.r[{n}] = cpu.mem.read8(cpu.r[{m}].wrapping_add(cpu.r[0])) as i8 as i32 as u32;"
        ),
        Op::Fldi0 => format!(
            "if cpu.fpscr & 0x200000 != 0 {{ cpu.xf[{n}] = 0; }} else {{ cpu.fr[{n}] = 0; }}"
        ),
        Op::Fldi1 => format!(
            "if cpu.fpscr & 0x200000 != 0 {{ cpu.xf[{n}] = 0x3f800000; }} else {{ cpu.fr[{n}] = 0x3f800000; }}"
        ),
        Op::Fadd => format!("dc::fpu::aot_fadd(cpu, {n}, {m});"),
        Op::Fmul => format!("dc::fpu::aot_fmul(cpu, {n}, {m});"),
        Op::Fmac => format!("dc::fpu::aot_fmac(cpu, {n}, {m});"),
        Op::Fsub => format!("dc::fpu::aot_fsub(cpu, {n}, {m});"),
        Op::Fabs => format!("dc::fpu::aot_fabs(cpu, {n});"),
        Op::Fsqrt => format!("dc::fpu::aot_fsqrt(cpu, {n});"),
        Op::Fsrra => format!("dc::fpu::aot_fsrra(cpu, {n});"),
        Op::Flds => format!("dc::fpu::aot_flds(cpu, {n});"),
        Op::Fsts => format!("dc::fpu::aot_fsts(cpu, {n});"),
        Op::Ftrc => format!("dc::fpu::aot_ftrc(cpu, {n});"),
        Op::Fdiv => format!("dc::fpu::aot_fdiv(cpu, {n}, {m});"),
        Op::Fneg => format!("dc::fpu::aot_fneg(cpu, {n});"),
        Op::Float => format!("dc::fpu::aot_float(cpu, {n});"),
        Op::FcmpEq => format!("dc::fpu::aot_fcmp_eq(cpu, {n}, {m});"),
        Op::FcmpGt => format!("dc::fpu::aot_fcmp_gt(cpu, {n}, {m});"),
        Op::FmovReg => format!("dc::fpu::aot_fmov_reg(cpu, {n}, {m});"),
        Op::MovBStoreDec => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(1); cpu.mem.write8(cpu.r[{n}], cpu.r[{m}] as u8);"
        ),
        Op::MovWStoreDec => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(2); cpu.mem.write16(cpu.r[{n}], cpu.r[{m}] as u16);"
        ),
        Op::MovLStoreDec => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(4); cpu.mem.write32(cpu.r[{n}], cpu.r[{m}]);"
        ),
        Op::MovLLoadDisp => format!("cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}].wrapping_add({du:#x}u32));"),
        Op::MovLStoreDisp => format!("cpu.mem.write32(cpu.r[{n}].wrapping_add({du:#x}u32), cpu.r[{m}]);"),
        Op::MovBStoreDispR0 => format!(
            "cpu.mem.write8(cpu.r[{m}].wrapping_add({du:#x}u32), cpu.r[0] as u8);"
        ),
        Op::MovWStoreDispR0 => format!(
            "cpu.mem.write16(cpu.r[{m}].wrapping_add({du:#x}u32), cpu.r[0] as u16);"
        ),
        Op::FmovStoreDec => format!(
            "dc::fpu::aot_fmov_store_dec(cpu, {n}, {m});"
        ),
        Op::FmovLoadRn => format!(
            "dc::fpu::aot_fmov_load_rn(cpu, {n}, {m});"
        ),
        Op::FmovLoadInc => format!(
            "dc::fpu::aot_fmov_load_inc(cpu, {n}, {m});"
        ),
        Op::FmovStoreR0 => format!(
            "dc::fpu::aot_fmov_store_r0(cpu, {n}, {m});"
        ),
        Op::FmovStoreRn => format!(
            "dc::fpu::aot_fmov_store_rn(cpu, {n}, {m});"
        ),
        Op::FmovLoadR0 => format!(
            "dc::fpu::aot_fmov_load_r0(cpu, {n}, {m});"
        ),
        Op::MovImm => format!("cpu.r[{n}] = {du:#x}u32;"),
        Op::MovReg => format!("cpu.r[{n}] = cpu.r[{m}];"),
        Op::Movt => format!("cpu.r[{n}] = cpu.t() as u32;"),
        Op::MulL => format!("cpu.macl = cpu.r[{n}].wrapping_mul(cpu.r[{m}]);"),
        Op::MulsW => format!(
            "cpu.macl = ((cpu.r[{n}] as i16 as i32).wrapping_mul(cpu.r[{m}] as i16 as i32)) as u32;"
        ),
        Op::MuluW => format!(
            "cpu.macl = (cpu.r[{n}] as u16 as u32).wrapping_mul(cpu.r[{m}] as u16 as u32);"
        ),
        Op::DmuluL => format!(
            "let dmulu_p = (cpu.r[{n}] as u64).wrapping_mul(cpu.r[{m}] as u64); cpu.mach = (dmulu_p >> 32) as u32; cpu.macl = dmulu_p as u32;"
        ),
        Op::DmulsL => format!(
            "let dmuls_p = (cpu.r[{n}] as i32 as i64).wrapping_mul(cpu.r[{m}] as i32 as i64) as u64; cpu.mach = (dmuls_p >> 32) as u32; cpu.macl = dmuls_p as u32;"
        ),
        Op::Xtrct => format!(
            "cpu.r[{n}] = (cpu.r[{m}] << 16) | (cpu.r[{n}] >> 16);"
        ),
        Op::Movca => format!("cpu.mem.write32(cpu.r[{n}], cpu.r[0]);"),
        Op::Sett => "cpu.set_t(true);".to_string(),
        Op::Clrt => "cpu.set_t(false);".to_string(),
        Op::MovLLoadPc => format!("cpu.r[{n}] = cpu.mem.read32({du:#x}u32);"),
        Op::MovWLoadPc => format!("cpu.r[{n}] = cpu.mem.read16({du:#x}u32) as i16 as i32 as u32;"),
        Op::MovA => format!("cpu.r[0] = {du:#x}u32;"),
        Op::Add => format!("cpu.r[{n}] = cpu.r[{n}].wrapping_add(cpu.r[{m}]);"),
        Op::AddImm => format!("cpu.r[{n}] = cpu.r[{n}].wrapping_add({du:#x}u32);"),
        Op::Addc => format!(
            "let addc_sum = cpu.r[{n}] as u64 + cpu.r[{m}] as u64 + cpu.t() as u64; cpu.r[{n}] = addc_sum as u32; cpu.set_t(addc_sum > 0xffff_ffff);"
        ),
        Op::Div0s => format!(
            "let div0s_q = cpu.r[{n}] & 0x80000000 != 0; let div0s_m = cpu.r[{m}] & 0x80000000 != 0; cpu.set_q(div0s_q); cpu.set_m(div0s_m); cpu.set_t(div0s_q != div0s_m);"
        ),
        Op::Div0u => "cpu.set_m(false); cpu.set_q(false); cpu.set_t(false);".to_string(),
        Op::Div1 => format!("cpu.div1({m}, {n});"),
        Op::Sub => format!("cpu.r[{n}] = cpu.r[{n}].wrapping_sub(cpu.r[{m}]);"),
        Op::Subc => format!(
            "let subc_diff = (cpu.r[{n}] as u64).wrapping_sub(cpu.r[{m}] as u64 + cpu.t() as u64); cpu.r[{n}] = subc_diff as u32; cpu.set_t(subc_diff > 0xffff_ffff);"
        ),
        Op::Dt => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(1); cpu.set_t(cpu.r[{n}] == 0);"
        ),
        Op::Tas => format!("cpu.aot_tas({n});"),
        Op::And => format!("cpu.r[{n}] &= cpu.r[{m}];"),
        Op::AndImm => format!("cpu.r[0] &= {du:#x}u32;"),
        Op::Or => format!("cpu.r[{n}] |= cpu.r[{m}];"),
        Op::OrImm => format!("cpu.r[0] |= {du:#x}u32;"),
        Op::Xor => format!("cpu.r[{n}] ^= cpu.r[{m}];"),
        Op::XorImm => format!("cpu.r[0] ^= {du:#x}u32;"),
        Op::Not => format!("cpu.r[{n}] = !cpu.r[{m}];"),
        Op::Neg => format!("cpu.r[{n}] = (cpu.r[{m}] as i32).wrapping_neg() as u32;"),
        Op::Tst => format!("cpu.set_t((cpu.r[{n}] & cpu.r[{m}]) == 0);"),
        Op::TstImm => format!("cpu.set_t((cpu.r[0] & {du:#x}u32) == 0);"),
        Op::CmpEq => format!("cpu.set_t(cpu.r[{n}] == cpu.r[{m}]);"),
        Op::CmpGe => format!("cpu.set_t((cpu.r[{n}] as i32) >= (cpu.r[{m}] as i32));"),
        Op::CmpGt => format!("cpu.set_t((cpu.r[{n}] as i32) > (cpu.r[{m}] as i32));"),
        Op::CmpHi => format!("cpu.set_t(cpu.r[{n}] > cpu.r[{m}]);"),
        Op::CmpHs => format!("cpu.set_t(cpu.r[{n}] >= cpu.r[{m}]);"),
        Op::CmpStr => format!(
            "let cmp_str_xor = cpu.r[{n}] ^ cpu.r[{m}]; cpu.set_t((cmp_str_xor & 0xFF00_0000 == 0) | (cmp_str_xor & 0x00FF_0000 == 0) | (cmp_str_xor & 0x0000_FF00 == 0) | (cmp_str_xor & 0x0000_00FF == 0));"
        ),
        Op::CmpEqImm => format!("cpu.set_t(cpu.r[0] == {du:#x}u32);"),
        Op::CmpPl => format!("cpu.set_t((cpu.r[{n}] as i32) > 0);"),
        Op::CmpPz => format!("cpu.set_t((cpu.r[{n}] as i32) >= 0);"),
        Op::Shll | Op::Shal => format!(
            "let shift_v = cpu.r[{n}]; cpu.set_t(shift_v & 0x8000_0000 != 0); cpu.r[{n}] = shift_v << 1;"
        ),
        Op::Shlr => format!(
            "let shift_v = cpu.r[{n}]; cpu.set_t(shift_v & 1 != 0); cpu.r[{n}] = shift_v >> 1;"
        ),
        Op::Rotl => format!(
            "let rot_v = cpu.r[{n}]; cpu.set_t(rot_v & 0x8000_0000 != 0); cpu.r[{n}] = rot_v.rotate_left(1);"
        ),
        Op::Rotr => format!(
            "let rot_v = cpu.r[{n}]; cpu.set_t(rot_v & 1 != 0); cpu.r[{n}] = rot_v.rotate_right(1);"
        ),
        Op::Rotcl => format!(
            "let rotcl_carry = cpu.r[{n}] & 0x80000000 != 0; cpu.r[{n}] = (cpu.r[{n}] << 1) | cpu.t() as u32; cpu.set_t(rotcl_carry);"
        ),
        Op::Rotcr => format!(
            "let rotcr_carry = cpu.r[{n}] & 1 != 0; cpu.r[{n}] = (cpu.r[{n}] >> 1) | ((cpu.t() as u32) << 31); cpu.set_t(rotcr_carry);"
        ),
        Op::Shar => format!(
            "let shift_v = cpu.r[{n}]; cpu.set_t(shift_v & 1 != 0); cpu.r[{n}] = ((shift_v as i32) >> 1) as u32;"
        ),
        Op::Shad => format!(
            "let shad_shift = cpu.r[{m}] as i32; let shad_amt = cpu.r[{m}] & 0x1f; cpu.r[{n}] = if shad_shift >= 0 {{ cpu.r[{n}] << shad_amt }} else if shad_amt == 0 {{ if (cpu.r[{n}] as i32) < 0 {{ 0xffff_ffff }} else {{ 0 }} }} else {{ ((cpu.r[{n}] as i32) >> (32 - shad_amt)) as u32 }};"
        ),
        Op::Shld => format!(
            "let shld_shift = cpu.r[{m}] as i32; let shld_amt = cpu.r[{m}] & 0x1f; cpu.r[{n}] = if shld_shift >= 0 {{ cpu.r[{n}] << shld_amt }} else if shld_amt == 0 {{ 0 }} else {{ cpu.r[{n}] >> (32 - shld_amt) }};"
        ),
        Op::Shll2 => format!("cpu.r[{n}] <<= 2;"),
        Op::Shlr2 => format!("cpu.r[{n}] >>= 2;"),
        Op::Shll8 => format!("cpu.r[{n}] <<= 8;"),
        Op::Shlr8 => format!("cpu.r[{n}] >>= 8;"),
        Op::Shll16 => format!("cpu.r[{n}] <<= 16;"),
        Op::Shlr16 => format!("cpu.r[{n}] >>= 16;"),
        Op::Extsb => format!("cpu.r[{n}] = cpu.r[{m}] as u8 as i8 as i32 as u32;"),
        Op::Extsw => format!("cpu.r[{n}] = cpu.r[{m}] as u16 as i16 as i32 as u32;"),
        Op::Extub => format!("cpu.r[{n}] = cpu.r[{m}] & 0xFF;"),
        Op::Extuw => format!("cpu.r[{n}] = cpu.r[{m}] & 0xFFFF;"),
        Op::SwapB => format!(
            "let swapb_v = cpu.r[{m}]; cpu.r[{n}] = (swapb_v & 0xFFFF_0000) | ((swapb_v & 0x00FF) << 8) | ((swapb_v >> 8) & 0x00FF);"
        ),
        Op::SwapW => format!("cpu.r[{n}] = cpu.r[{m}].rotate_left(16);"),
        Op::StsLPr => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(4); cpu.mem.write32(cpu.r[{n}], cpu.pr);"
        ),
        Op::StsPr => format!("cpu.r[{n}] = cpu.pr;"),
        Op::StsMach => format!("cpu.r[{n}] = cpu.mach;"),
        Op::StsMacl => format!("cpu.r[{n}] = cpu.macl;"),
        Op::StsFpul => format!("cpu.r[{n}] = cpu.fpul;"),
        Op::LdsPr => format!("cpu.pr = cpu.r[{n}];"),
        Op::LdsMach => format!("cpu.mach = cpu.r[{n}];"),
        Op::LdsMacl => format!("cpu.macl = cpu.r[{n}];"),
        Op::LdcSr => format!(
            "if cpu.sr & 0x40000000 == 0 {{ cpu.aot_fault = Some({pc:#x}); cpu.pc = {pc:#x}; return; }} cpu.sr = cpu.r[{n}] & 0x700083f3; cpu.sync_bank();"
        ),
        Op::LdcGbr => format!("cpu.gbr = cpu.r[{n}];"),
        Op::LdcVbr => format!("cpu.vbr = cpu.r[{n}];"),
        Op::LdcSsr => format!("cpu.ssr = cpu.r[{n}];"),
        Op::LdcSpc => format!("cpu.spc = cpu.r[{n}];"),
        Op::StcSr => format!("cpu.r[{n}] = cpu.sr;"),
        Op::StcGbr => format!("cpu.r[{n}] = cpu.gbr;"),
        Op::StcVbr => format!("cpu.r[{n}] = cpu.vbr;"),
        Op::LdsLPr => format!(
            "cpu.pr = cpu.mem.read32(cpu.r[{n}]); cpu.r[{n}] = cpu.r[{n}].wrapping_add(4);"
        ),
        Op::StcLSr => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.sr);"
        ),
        Op::StcLGbr => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.gbr);"
        ),
        Op::StcLVbr => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.vbr);"
        ),
        Op::StcLSsr => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.ssr);"
        ),
        Op::StcLSpc => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.spc);"
        ),
        Op::StcLSgr => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.sgr);"
        ),
        Op::StcLBank => {
            let bank = (m as usize).wrapping_sub(8) & 7;
            format!(
                "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.bank[{bank}]);"
            )
        }
        Op::StsLMach => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.mach);"
        ),
        Op::StsLMacl => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.macl);"
        ),
        Op::StsLFpul => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.fpul);"
        ),
        Op::StsLFpscr => format!(
            "let a = cpu.r[{n}].wrapping_sub(4); cpu.r[{n}] = a; cpu.mem.write32(a, cpu.fpscr);"
        ),
        Op::StsFpscr => format!("cpu.r[{n}] = cpu.fpscr;"),
        Op::LdcLSr => format!(
            "let a = cpu.r[{n}]; if cpu.sr & 0x40000000 == 0 {{ cpu.aot_fault = Some({pc:#x}); cpu.pc = {pc:#x}; return; }} cpu.sr = cpu.mem.read32(a) & 0x700083f3; cpu.r[{n}] = a.wrapping_add(4); cpu.sync_bank();"
        ),
        Op::LdcLGbr => format!(
            "let a = cpu.r[{n}]; cpu.gbr = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdcLVbr => format!(
            "let a = cpu.r[{n}]; cpu.vbr = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdcLSsr => format!(
            "let a = cpu.r[{n}]; cpu.ssr = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdcLSpc => format!(
            "let a = cpu.r[{n}]; cpu.spc = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdcLSgr => format!(
            "let a = cpu.r[{n}]; cpu.sgr = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdcLBank => {
            let bank = (m as usize).wrapping_sub(8) & 7;
            format!(
                "let a = cpu.r[{n}]; cpu.bank[{bank}] = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
            )
        }
        Op::LdsLMach => format!(
            "let a = cpu.r[{n}]; cpu.mach = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdsLMacl => format!(
            "let a = cpu.r[{n}]; cpu.macl = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdsLFpul => format!(
            "let a = cpu.r[{n}]; cpu.fpul = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdsLFpscr => format!(
            "let a = cpu.r[{n}]; cpu.fpscr = cpu.mem.read32(a); cpu.r[{n}] = a.wrapping_add(4);"
        ),
        Op::LdsFpul => format!("cpu.fpul = cpu.r[{n}];"),
        Op::LdsFpscr => format!("cpu.fpscr = cpu.r[{n}];"),
        Op::Fsca => format!("dc::fpu::aot_fsca(cpu, {n});"),
        Op::Fipr => format!("dc::fpu::aot_fipr(cpu, {n});"),
        Op::Ftrv => format!("dc::fpu::aot_ftrv(cpu, {n});"),
        Op::Frchg => "cpu.fpscr ^= 1 << 21;".to_string(),
        Op::Fschg => "cpu.fpscr ^= 1 << 20;".to_string(),
        Op::Fpchg => "cpu.fpscr ^= 1 << 19;".to_string(),
        Op::Pref => format!("cpu.mem.pref(cpu.r[{n}]);"),
        Op::Ocbi | Op::Ocbp | Op::Ocbwb | Op::Icbi | Op::Synco | Op::Ldtlb
        | Op::Sleep | Op::Nop => String::new(),
        // Unsupported guest instructions must stop AOT execution at this PC;
        // generated code must never silently fall back to the interpreter.
        _ => {
            out.push_str(&format!(
                "cpu.mem.pc = {pc:#x};\ncpu.aot_fault = Some({pc:#x});\ncpu.pc = {pc:#x};\nreturn;\n"
            ));
            return false;
        }
    };
    out.push_str(&format!("cpu.mem.pc = {pc:#x};\n"));
    if account_step {
        out.push_str("cpu.steps = cpu.steps.wrapping_add(1);\n");
    }
    out.push_str(&line);
    out.push('\n');
    if account_step {
        out.push_str("cpu.mem.tick_video(1);\n");
    }
    true
}

fn emit_control_begin(pc: u32, total_steps: u64, out: &mut String) {
    out.push_str(&format!("cpu.mem.pc = {pc:#x};\ncpu.steps = cpu.steps.wrapping_add({total_steps});\n"));
}

fn emit_control_end(total_steps: u64, out: &mut String) {
    out.push_str(&format!("cpu.mem.tick_video({total_steps});\n"));
}

fn emit_block(
    b: &super::discover::Block,
    context_ops: bool,
    internal_blocks: Option<&std::collections::HashSet<u32>>,
    out: &mut String,
) {
    let is_internal = |addr: u32| internal_blocks.is_some_and(|set| set.contains(&addr));
    let mut next_insn_pc = b.addr;
    let mut block_steps: u64 = 0;
    for insn in &b.insns {
        let _ = emit_insn_mode(insn, next_insn_pc, false, context_ops, out);
        block_steps += 1;
        next_insn_pc = next_insn_pc.wrapping_add(2);
    }
    let delay = |out: &mut String, d: &Option<Insn>| {
        if let Some(d) = d {
            let _ = emit_insn_mode(d, next_insn_pc.wrapping_add(2), false, context_ops, out);
        }
    };
    let ctrl_steps = block_steps + 1;
    match &b.end {
        End::Fallthrough { next } => {
            if block_steps > 0 {
                out.push_str(&format!(
                    "cpu.steps = cpu.steps.wrapping_add({block_steps});\ncpu.mem.tick_video({block_steps});\n"
                ));
            }
            if is_internal(*next) {
                out.push_str(&format!("cpu.pc = {next:#x};\n"));
            } else {
                out.push_str(&format!("cpu.pc = {next:#x};\nreturn;\n"));
            }
        }
        End::Branch { target, cond: None, delay: d, .. } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            if is_internal(*target) {
                out.push_str(&format!("cpu.pc = {target:#x};\n"));
            } else {
                out.push_str(&format!("cpu.pc = {target:#x};\nreturn;\n"));
            }
        }
        End::Branch { target, cond: Some(want_t), fallthrough, delay: d } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            out.push_str(&format!("let take = cpu.t() == {want_t};\n"));
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            let t_in = is_internal(*target);
            let f_in = is_internal(*fallthrough);
            match (t_in, f_in) {
                (true, true) => out.push_str(&format!(
                    "if take {{ cpu.pc = {target:#x}; }} else {{ cpu.pc = {fallthrough:#x}; }}\n"
                )),
                (true, false) => out.push_str(&format!(
                    "if take {{ cpu.pc = {target:#x}; }} else {{ cpu.pc = {fallthrough:#x}; return; }}\n"
                )),
                (false, true) => out.push_str(&format!(
                    "if take {{ cpu.pc = {target:#x}; return; }} else {{ cpu.pc = {fallthrough:#x}; }}\n"
                )),
                (false, false) => out.push_str(&format!(
                    "if take {{ cpu.pc = {target:#x}; }} else {{ cpu.pc = {fallthrough:#x}; }} return;\n"
                )),
            }
        }
        End::Call { target, ret, delay: d } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            out.push_str(&format!("cpu.pr = {ret:#x};\n"));
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            out.push_str(&format!("cpu.pc = {target:#x};\nreturn;\n"));
        }
        End::CallReg { reg, ret, delay: d } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            // il bersaglio si legge prima del delay slot, come fa l'hardware
            out.push_str(&format!("let call_target = cpu.r[{reg}];\ncpu.pr = {ret:#x};\n"));
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            out.push_str("cpu.pc = call_target;\nreturn;\n");
        }
        End::Return { delay: d, from_exception: false } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            out.push_str("cpu.pc = cpu.pr;\nreturn;\n");
        }
        End::Return { delay: d, from_exception: true } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            out.push_str("cpu.sr = cpu.ssr;\ncpu.sync_bank();\n");
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            out.push_str("cpu.mem.on_rte();\ncpu.pc = cpu.spc;\nreturn;\n");
        }
        End::Indirect { reg, delay: d } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            out.push_str(&format!("let jump_target = cpu.r[{reg}];\n"));
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            out.push_str("cpu.pc = jump_target;\nreturn;\n");
        }
        End::Braf { reg, base, delay: d } => {
            emit_control_begin(next_insn_pc, ctrl_steps, out);
            out.push_str(&format!("let jump_target = {base:#x}u32.wrapping_add(cpu.r[{reg}]);\n"));
            delay(out, d);
            emit_control_end(ctrl_steps, out);
            out.push_str("cpu.pc = jump_target;\nreturn;\n");
        }
        End::Fallback { addr } => {
            if block_steps > 0 {
                out.push_str(&format!(
                    "cpu.steps = cpu.steps.wrapping_add({block_steps});\ncpu.mem.tick_video({block_steps});\n"
                ));
            }
            out.push_str(&format!("cpu.aot_fault = Some({addr:#x});\ncpu.pc = {addr:#x};\nreturn;\n"));
        }
    }
}

/// Il testo di una funzione tradotta.
pub fn emit_function(f: &Function) -> String {
    emit_function_with(f, false)
}

/// Like `emit_function`, but enables the exception-context save/restore and
/// FSCA forms only for the runtime vector and its handler. Other functions keep
/// the conservative fallback so the known boot path stays byte-identical.
pub fn emit_function_with(f: &Function, context_ops: bool) -> String {
    let name = format!("f_{:08x}", f.entry);
    let block_addrs: std::collections::HashSet<u32> = f.blocks.iter().map(|b| b.addr).collect();
    let has_internal_edge = f.blocks.iter().any(|b| match &b.end {
        End::Fallthrough { next } => block_addrs.contains(next),
        End::Branch { target, cond, fallthrough, .. } => {
            block_addrs.contains(target) || (cond.is_some() && block_addrs.contains(fallthrough))
        }
        _ => false,
    });
    let mut out = String::new();
    out.push_str(&format!("pub fn {name}(cpu: &mut Cpu) {{\n"));
    if has_internal_edge {
        out.push_str("    let mut budget: u32 = 128;\n");
        out.push_str("    loop {\n");
        out.push_str("        match cpu.pc {\n");
        for b in &f.blocks {
            out.push_str(&format!("            {:#x}u32 => {{\n", b.addr));
            let mut body = String::new();
            emit_block(b, context_ops, Some(&block_addrs), &mut body);
            for line in body.lines() {
                out.push_str("                ");
                out.push_str(line);
                out.push('\n');
            }
            out.push_str("            }\n");
        }
        out.push_str("            _ => return,\n");
        out.push_str("        }\n");
        out.push_str("        budget -= 1;\n");
        out.push_str("        if budget == 0 || cpu.mem.irq_pending() {\n");
        out.push_str("            return;\n");
        out.push_str("        }\n");
        out.push_str("    }\n}\n\n");
    } else {
        out.push_str("    match cpu.pc {\n");
        for b in &f.blocks {
            out.push_str(&format!("            {:#x}u32 => {{\n", b.addr));
            let mut body = String::new();
            emit_block(b, context_ops, None, &mut body);
            for line in body.lines() {
                out.push_str("                ");
                out.push_str(line);
                out.push('\n');
            }
            out.push_str("            }\n");
        }
        out.push_str("        _ => {}\n");
        out.push_str("    }\n}\n\n");
    }
    out
}

/// L'intestazione di un modulo di codice tradotto.
pub fn header() -> String {
    header_for("crate")
}

/// Header for either an inline module (`core_path = "crate"`) or a standalone
/// parallel generated crate (`core_path = "segagt_core"`).
pub fn header_for(core_path: &str) -> String {
    let mut out = String::new();
    out.push_str("// Generato dal traduttore SH-4 → Rust. Non modificare a mano.\n");
    out.push_str("#![allow(dead_code, unused_imports, unused_mut, unused_parens, unreachable_code)]\n");
    out.push_str(&format!("use {core_path}::dc::{{self, Cpu}};\nuse {core_path}::sh4;\n\n"));
    out
}

/// La tabella che dall'indirizzo porta alla funzione tradotta.
pub fn lookup(entries: &[(u32, u32)]) -> String {
    let mut out = String::new();
    out.push_str("pub fn lookup(addr: u32) -> Option<fn(&mut Cpu)> {\n    match addr {\n");
    for (addr, function) in entries {
        out.push_str(&format!("        {addr:#x} => Some(f_{function:08x}),\n"));
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out
}

/// Static slice of `(block_pc, fn_ptr)` entries used by `generated.rs` to
/// populate an O(1) direct-mapped dispatch table once at startup.
pub fn entries_table(entries: &[(u32, u32)]) -> String {
    let mut out = String::new();
    out.push_str("pub const ENTRIES: &[(u32, fn(&mut Cpu))] = &[\n");
    for (addr, function) in entries {
        out.push_str(&format!("    ({addr:#x}, f_{function:08x}),\n"));
    }
    out.push_str("];\n");
    out
}

#[cfg(test)]
mod tests {
    use super::{emit_function, emit_insn, lookup};
    use crate::sh4::discover::{Block, End, Function};
    use crate::sh4::decode::{Insn, Op};

    #[test]
    fn rte_restores_active_register_bank_before_returning_to_interrupted_code() {
        let function = Function {
            entry: 0x8C00_0600,
            blocks: vec![Block {
                addr: 0x8C00_0600,
                insns: vec![],
                // R0 is banked; R8 is not. This slot distinguishes whether
                // the saved SR bank is active before the delay-slot executes.
                end: End::Return {
                    delay: Some(crate::sh4::decode::decode(0x6803, 0x8C00_0602)),
                    from_exception: true,
                },
            }],
        };
        let generated = emit_function(&function);
        let restore_sr = generated.find("cpu.sr = cpu.ssr;").unwrap();
        let restore_bank = generated.find("cpu.sync_bank();").unwrap();
        let delay_slot = generated.find("cpu.r[8] = cpu.r[0];").unwrap();
        let return_to_guest = generated.find("cpu.pc = cpu.spc;").unwrap();
        assert!(
            restore_sr < restore_bank && restore_bank < delay_slot && delay_slot < return_to_guest,
            "RTE must restore SR and the selected register bank before its delay slot, then resume guest code: {generated}"
        );
    }

    #[test]
    fn lookup_maps_each_basic_block_to_its_owning_function() {
        let generated = lookup(&[(0x1000, 0x1000), (0x1004, 0x1000)]);
        assert!(generated.contains("0x1004 => Some(f_00001000)"));
    }

    #[test]
    fn swapb_swaps_bytes_for_distinct_and_same_registers() {
        let mut distinct = String::new();
        let insn = crate::sh4::decode::decode(0x6318, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapB);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut distinct);
        assert!(
            distinct.contains(
                "let swapb_v = cpu.r[1]; cpu.r[3] = (swapb_v & 0xFFFF_0000) | ((swapb_v & 0x00FF) << 8) | ((swapb_v >> 8) & 0x00FF);"
            ),
            "{distinct}"
        );
        assert!(!distinct.contains("aot_fault"), "{distinct}");

        let mut same = String::new();
        let insn = crate::sh4::decode::decode(0x6338, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapB);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut same);
        assert!(
            same.contains(
                "let swapb_v = cpu.r[3]; cpu.r[3] = (swapb_v & 0xFFFF_0000) | ((swapb_v & 0x00FF) << 8) | ((swapb_v >> 8) & 0x00FF);"
            ),
            "{same}"
        );
        assert!(!same.contains("aot_fault"), "{same}");
    }

    #[test]
    fn swapw_rotates_by_16_for_distinct_and_same_registers() {
        let mut distinct = String::new();
        let insn = crate::sh4::decode::decode(0x6319, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapW);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut distinct);
        assert!(distinct.contains("cpu.r[3] = cpu.r[1].rotate_left(16);"), "{distinct}");
        assert!(!distinct.contains("aot_fault"), "{distinct}");

        let mut same = String::new();
        let insn = crate::sh4::decode::decode(0x6339, 0x8C0C_AB46);
        assert_eq!(insn.op, Op::SwapW);
        emit_insn(&insn, 0x8C0C_AB46, true, &mut same);
        assert!(same.contains("cpu.r[3] = cpu.r[3].rotate_left(16);"), "{same}");
        assert!(!same.contains("aot_fault"), "{same}");
    }

    #[test]
    fn tst_sets_only_the_t_bit_from_the_register_mask() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x2638, 0x1000);
        assert_eq!(insn.op, Op::Tst);
        emit_insn(&insn, 0x1000, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\ncpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.set_t((cpu.r[6] & cpu.r[3]) == 0);\ncpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn addc_writes_low_sum_and_sets_t_only_for_unsigned_carry() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x323E, 0x8C18_212C);
        assert_eq!(insn.op, Op::Addc);
        emit_insn(&insn, 0x8C18_212C, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c18212c;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let addc_sum = cpu.r[2] as u64 + cpu.r[3] as u64 + cpu.t() as u64; cpu.r[2] = addc_sum as u32; cpu.set_t(addc_sum > 0xffff_ffff);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn cmp_str_sets_t_when_any_corresponding_byte_matches() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x232C, 0x1000);
        assert_eq!(insn.op, Op::CmpStr);
        emit_insn(&insn, 0x1000, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let cmp_str_xor = cpu.r[3] ^ cpu.r[2]; cpu.set_t((cmp_str_xor & 0xFF00_0000 == 0) | (cmp_str_xor & 0x00FF_0000 == 0) | (cmp_str_xor & 0x0000_FF00 == 0) | (cmp_str_xor & 0x0000_00FF == 0));\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mov_l_store_r0_writes_m_plus_r0_to_n() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0456, 0x8C18_15E0);
        assert_eq!(insn.op, Op::MovLStoreR0);
        emit_insn(&insn, 0x8C18_15E0, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1815e0;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write32(cpu.r[4].wrapping_add(cpu.r[0]), cpu.r[5]);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mov_w_store_r0_wraps_address_writes_only_halfword_and_preserves_flags() {
        let pc = 0x8C14_71FC;
        let insn = crate::sh4::decode::decode(0x0455, pc);
        assert_eq!(insn.op, Op::MovWStoreR0);

        let mut generated = String::new();
        emit_insn(&insn, pc, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1471fc;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write16(cpu.r[4].wrapping_add(cpu.r[0]), cpu.r[5] as u16);\n\
             cpu.mem.tick_video(1);\n"
        );

        let mut cpu = crate::dc::Cpu::new();
        cpu.r[0] = 1;
        cpu.r[4] = 0xFFFF_FFFF;
        cpu.r[5] = 0x1234_BEEF;
        cpu.mem.write32(0, 0xA1B2_C3D4);
        cpu.sr = 0x4000_00F1;
        let sr_before = cpu.sr;
        cpu.exec_insn(&insn);
        assert_eq!(cpu.mem.read32(0), 0xA1B2_BEEF);
        assert_eq!(cpu.mem.read8(2), 0xB2);
        assert_eq!(cpu.mem.read8(3), 0xA1);
        assert_eq!(cpu.sr, sr_before);
    }

    #[test]
    fn mov_l_load_r0_reads_m_plus_r0_into_n() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x004E, 0x8C1A_837A);
        assert_eq!(insn.op, Op::MovLLoadR0);
        emit_insn(&insn, 0x8C1A_837A, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a837a;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.r[0] = cpu.mem.read32(cpu.r[4].wrapping_add(cpu.r[0]));\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mov_b_load_r0_sign_extends_indexed_byte_into_n() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x014C, 0x8C1A_9348);
        assert_eq!(insn.op, Op::MovBLoadR0);
        emit_insn(&insn, 0x8C1A_9348, true, &mut generated);
        assert_eq!(
            generated,
            concat!(
                "cpu.mem.pc = 0x8c1a9348;\n",
                "cpu.steps = cpu.steps.wrapping_add(1);\n",
                "cpu.r[1] = cpu.mem.read8(cpu.r[4].wrapping_add(cpu.r[0])) as i8 as i32 as u32;\n",
                "cpu.mem.tick_video(1);\n"
            )
        );
    }

    #[test]
    fn fldi0_writes_zero_to_selected_fr_bank_without_touching_other_bank() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF48D, 0x8C14_A100);
        assert_eq!(insn.op, Op::Fldi0);
        emit_insn(&insn, 0x8C14_A100, true, &mut generated);
        assert_eq!(
            generated,
            concat!(
                "cpu.mem.pc = 0x8c14a100;\n",
                "cpu.steps = cpu.steps.wrapping_add(1);\n",
                "if cpu.fpscr & 0x200000 != 0 { cpu.xf[4] = 0; } else { cpu.fr[4] = 0; }\n",
                "cpu.mem.tick_video(1);\n"
            )
        );
    }

    #[test]
    fn fldi1_emits_single_precision_one_to_selected_fr_bank() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF49D, 0x8C14_A526);
        assert_eq!(insn.op, Op::Fldi1);
        emit_insn(&insn, 0x8C14_A526, true, &mut generated);
        assert!(generated.contains(
            "if cpu.fpscr & 0x200000 != 0 { cpu.xf[4] = 0x3f800000; } else { cpu.fr[4] = 0x3f800000; }"
        ));
    }

    #[test]
    fn fadd_emits_shared_active_bank_and_precision_semantics() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF440, 0x8C14_A528);
        assert_eq!(insn.op, Op::Fadd);
        emit_insn(&insn, 0x8C14_A528, true, &mut generated);
        assert!(generated.contains("aot_fadd(cpu, 4, 4);"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn fmul_emits_shared_active_bank_and_precision_semantics() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF342, 0x8C18_2932);
        assert_eq!(insn.op, Op::Fmul);
        emit_insn(&insn, 0x8C18_2932, true, &mut generated);
        assert!(generated.contains("aot_fmul(cpu, 3, 4);"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn ftrc_emits_shared_interpreter_semantics() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0xF33D, 0x8C18_2934);
        assert_eq!(insn.op, Op::Ftrc);
        emit_insn(&insn, 0x8C18_2934, true, &mut generated);
        assert!(generated.contains("aot_ftrc(cpu, 3);"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn sts_fpul_emits_register_transfer_without_native_fault() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x035A, 0x8C18_293C);
        assert_eq!(insn.op, Op::StsFpul);
        emit_insn(&insn, 0x8C18_293C, true, &mut generated);
        assert!(generated.contains("cpu.r[3] = cpu.fpul;"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn fmov_aot_emission_uses_shared_sz_aware_helpers() {
        for (raw, expected) in [
            (0xFDF9, "aot_fmov_load_inc(cpu, 13, 15);"),
            (0xF343, "aot_fdiv(cpu, 3, 4);"),
            (0xF44D, "aot_fneg(cpu, 4);"),
            (0xF447, "aot_fmov_store_r0(cpu, 4, 4);"),
            (0xF45B, "aot_fmov_store_dec(cpu, 4, 5);"),
            (0xF34A, "aot_fmov_store_rn(cpu, 3, 4);"),
            (0xF448, "aot_fmov_load_rn(cpu, 4, 4);"),
            (0xF346, "aot_fmov_load_r0(cpu, 3, 4);"),
        ] {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x1000);
            emit_insn(&insn, 0x1000, true, &mut generated);
            assert!(generated.contains(expected), "{generated}");
        }
    }

    #[test]
    fn shld_uses_signed_shift_count_for_logical_left_or_right() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x473D, 0x8C18_172E);
        assert_eq!(insn.op, Op::Shld);
        emit_insn(&insn, 0x8C18_172E, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c18172e;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let shld_shift = cpu.r[3] as i32; let shld_amt = cpu.r[3] & 0x1f; cpu.r[7] = if shld_shift >= 0 { cpu.r[7] << shld_amt } else if shld_amt == 0 { 0 } else { cpu.r[7] >> (32 - shld_amt) };\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.set_t"), "SHLD does not change T: {generated}");
    }

    #[test]
    fn shad_uses_signed_right_shift_and_preserves_t() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x412C, 0x8C1A_9A04);
        assert_eq!(insn.op, Op::Shad);
        emit_insn(&insn, 0x8C1A_9A04, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a9a04;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let shad_shift = cpu.r[2] as i32; let shad_amt = cpu.r[2] & 0x1f; cpu.r[1] = if shad_shift >= 0 { cpu.r[1] << shad_amt } else if shad_amt == 0 { if (cpu.r[1] as i32) < 0 { 0xffff_ffff } else { 0 } } else { ((cpu.r[1] as i32) >> (32 - shad_amt)) as u32 };\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.set_t"), "SHAD does not change T: {generated}");
    }

    #[test]
    fn div0s_sets_q_m_and_t_from_operand_signs() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x2127, 0x8C0C_AB9E);
        assert_eq!(insn.op, Op::Div0s);
        emit_insn(&insn, 0x8C0C_AB9E, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0cab9e;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let div0s_q = cpu.r[1] & 0x80000000 != 0; let div0s_m = cpu.r[2] & 0x80000000 != 0; cpu.set_q(div0s_q); cpu.set_m(div0s_m); cpu.set_t(div0s_q != div0s_m);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn div0u_clears_q_m_and_t_without_faulting() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0019, 0x8C0C_ADC4);
        assert_eq!(insn.op, Op::Div0u);
        emit_insn(&insn, 0x8C0C_ADC4, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0cadc4;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.set_m(false); cpu.set_q(false); cpu.set_t(false);\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.aot_fault"));
    }

    #[test]
    fn lds_fpul_register_form_is_emitted_without_fault() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x435A, 0x8C14_A852);
        assert_eq!(insn.op, Op::LdsFpul);
        emit_insn(&insn, 0x8C14_A852, true, &mut generated);
        assert!(generated.contains("cpu.fpul = cpu.r[3];"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn ocbi_is_a_noop_without_fault() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0493, 0x8C16_A154);
        assert_eq!(insn.op, Op::Ocbi);
        emit_insn(&insn, 0x8C16_A154, true, &mut generated);
        assert!(generated.contains("cpu.mem.pc = 0x8c16a154;"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn subc_writes_low_difference_and_sets_t_for_unsigned_borrow() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x333A, 0x8C0C_ABA0);
        assert_eq!(insn.op, Op::Subc);
        emit_insn(&insn, 0x8C0C_ABA0, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0caba0;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let subc_diff = (cpu.r[3] as u64).wrapping_sub(cpu.r[3] as u64 + cpu.t() as u64); cpu.r[3] = subc_diff as u32; cpu.set_t(subc_diff > 0xffff_ffff);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mulu_writes_unsigned_16x16_product_to_macl() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x220E, 0x8C16_BD0E);
        assert_eq!(insn.op, Op::MuluW);
        emit_insn(&insn, 0x8C16_BD0E, true, &mut generated);
        assert!(
            generated.contains(
                "cpu.macl = (cpu.r[2] as u16 as u32).wrapping_mul(cpu.r[0] as u16 as u32);"
            ),
            "{generated}"
        );
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn rotr_rotates_right_and_sets_t_from_lsb() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4005, 0x8C1A_8B08);
        assert_eq!(insn.op, Op::Rotr);
        emit_insn(&insn, 0x8C1A_8B08, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a8b08;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let rot_v = cpu.r[0]; cpu.set_t(rot_v & 1 != 0); cpu.r[0] = rot_v.rotate_right(1);\n\
             cpu.mem.tick_video(1);\n"
        );
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn rotcr_rotates_t_into_msb_and_lsb_into_t() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4225, 0x8C0C_AD8C);
        assert_eq!(insn.op, Op::Rotcr);
        emit_insn(&insn, 0x8C0C_AD8C, true, &mut generated);
        assert!(generated.contains("rotcr_carry"), "{generated}");
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn rotcl_shifts_old_t_into_register_and_old_msb_into_t() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4124, 0x8C0C_ABA6);
        assert_eq!(insn.op, Op::Rotcl);
        emit_insn(&insn, 0x8C0C_ABA6, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0caba6;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let rotcl_carry = cpu.r[1] & 0x80000000 != 0; cpu.r[1] = (cpu.r[1] << 1) | cpu.t() as u32; cpu.set_t(rotcl_carry);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn div1_delegates_to_cpu_q_m_t_transition_helper() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x3304, 0x8C0C_ABA8);
        assert_eq!(insn.op, Op::Div1);
        emit_insn(&insn, 0x8C0C_ABA8, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0caba8;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.div1(0, 3);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn mul_l_writes_low_unsigned_product_to_macl() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0237, 0x8C1A_8FC4);
        assert_eq!(insn.op, Op::MulL);
        emit_insn(&insn, 0x8C1A_8FC4, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c1a8fc4;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.macl = cpu.r[2].wrapping_mul(cpu.r[3]);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn sts_macl_in_bsr_delay_slot_keeps_pr_and_single_cycle_accounting() {
        let call_pc = 0x8C1A_8FC6;
        let delay_pc = 0x8C1A_8FC8;
        let return_pc = 0x8C1A_8FCA;
        let target = 0x8C1A_85C0;
        let delay = crate::sh4::decode::decode(0x041A, delay_pc);
        assert_eq!(delay.op, Op::StsMacl);

        let function = Function {
            entry: call_pc,
            blocks: vec![Block {
                addr: call_pc,
                insns: vec![],
                end: End::Call { target, ret: return_pc, delay: Some(delay) },
            }],
        };
        let generated = emit_function(&function);
        let pr = generated.find("cpu.pr = 0x8c1a8fca;").unwrap();
        let slot = generated.find("cpu.mem.pc = 0x8c1a8fc8;").unwrap();
        assert!(generated.contains("cpu.r[4] = cpu.macl;"), "unsupported delay slot: {generated}");
        let write = generated.find("cpu.r[4] = cpu.macl;").unwrap();
        let tick = generated.find("cpu.mem.tick_video(1);").unwrap();
        let jump = generated.find("cpu.pc = 0x8c1a85c0;").unwrap();
        assert!(pr < slot && slot < write && write < tick && tick < jump, "{generated}");
        assert_eq!(generated.matches("cpu.steps = cpu.steps.wrapping_add(1);").count(), 1);
        assert_eq!(generated.matches("cpu.mem.tick_video(1);").count(), 1);
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn mov_b_load_inc_sign_extends_and_only_increments_distinct_source() {
        for (opcode, expected) in [
            (0x6274, "cpu.r[2] = cpu.mem.read8(cpu.r[7]) as i8 as i32 as u32; cpu.r[7] = cpu.r[7].wrapping_add(1);"),
            (0x6224, "cpu.r[2] = cpu.mem.read8(cpu.r[2]) as i8 as i32 as u32;"),
        ] {
            let mut generated = String::new();
            emit_insn(&crate::sh4::decode::decode(opcode, 0x1000), 0x1000, false, &mut generated);
            assert_eq!(generated, format!("cpu.mem.pc = 0x1000;\n{expected}\n"));
        }
    }

    #[test]
    fn mov_b_store_r0_emits_wrapping_byte_address_and_matches_cpu_memory_effect() {
        let pc = 0x8C19_5D58;
        let insn = crate::sh4::decode::decode(0x0E44, pc);
        assert_eq!(insn.op, Op::MovBStoreR0);

        let mut generated = String::new();
        emit_insn(&insn, pc, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c195d58;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write8(cpu.r[14].wrapping_add(cpu.r[0]), cpu.r[4] as u8);\n\
             cpu.mem.tick_video(1);\n"
        );

        let mut cpu = crate::dc::Cpu::new();
        cpu.r[14] = 0xFFFF_FFF0;
        cpu.r[0] = 0x40;
        cpu.r[4] = 0x1234_56AB;
        cpu.mem.write32(0x30, 0xA1B2_C3D4);
        let sr_before = cpu.sr;
        cpu.exec_insn(&insn);
        assert_eq!(cpu.mem.read8(0x30), 0xAB);
        assert_eq!(cpu.mem.read8(0x31), 0xC3);
        assert_eq!(cpu.sr, sr_before);
    }

    #[test]
    fn mov_b_store_disp_r0_wraps_address_and_preserves_adjacent_bytes_and_flags() {
        let pc = 0x8C0C_B054;
        let insn = crate::sh4::decode::decode(0x8011, pc);
        assert_eq!(insn.op, Op::MovBStoreDispR0);

        let mut generated = String::new();
        emit_insn(&insn, pc, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c0cb054;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.mem.write8(cpu.r[1].wrapping_add(0x1u32), cpu.r[0] as u8);\n\
             cpu.mem.tick_video(1);\n"
        );

        let mut cpu = crate::dc::Cpu::new();
        cpu.r[0] = 0x1234_56AB;
        cpu.r[1] = 0xFFFF_FFFF;
        cpu.mem.write32(0, 0xA1B2_C3D4);
        cpu.sr = 0x4000_00F1;
        let sr_before = cpu.sr;
        cpu.exec_insn(&insn);
        assert_eq!(cpu.mem.read8(0), 0xAB);
        assert_eq!(cpu.mem.read8(1), 0xC3);
        assert_eq!(cpu.mem.read8(2), 0xB2);
        assert_eq!(cpu.sr, sr_before);
    }

    #[test]
    fn mov_b_load_disp_r0_sign_extends_from_base_plus_byte_displacement() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x844C, 0x8C14_877C);
        assert_eq!(insn.op, Op::MovBLoadDispR0);
        emit_insn(&insn, 0x8C14_877C, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c14877c;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.r[0] = cpu.mem.read8(cpu.r[4].wrapping_add(0xcu32)) as i8 as i32 as u32;\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn stc_sr_copies_status_to_the_encoded_register() {
        let mut generated = String::new();
        emit_insn(&crate::sh4::decode::decode(0x0502, 0x1000), 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[5] = cpu.sr;\n");
    }

    #[test]
    fn ldc_sr_requires_privilege_masks_status_and_syncs_register_bank() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x400E, 0x1000);
        assert_eq!(insn.op, Op::LdcSr);
        emit_insn(&insn, 0x1000, false, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\n\
             if cpu.sr & 0x40000000 == 0 { cpu.aot_fault = Some(0x1000); cpu.pc = 0x1000; return; } \
             cpu.sr = cpu.r[0] & 0x700083f3; cpu.sync_bank();\n"
        );
    }

    #[test]
    fn stc_vbr_copies_vector_base_to_encoded_register() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x0E22, 0x1000);
        assert_eq!(insn.op, Op::StcVbr);
        emit_insn(&insn, 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[14] = cpu.vbr;\n");
    }

    #[test]
    fn ocbp_emits_a_timed_noop() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x04A3, 0x1000);
        assert_eq!(insn.op, Op::Ocbp);
        emit_insn(&insn, 0x1000, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x1000;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             \n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn dt_decrements_register_sets_t_on_zero_and_accounts_instruction() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4510, 0x8C16_AEF6);
        assert_eq!(insn.op, Op::Dt);
        emit_insn(&insn, 0x8C16_AEF6, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c16aef6;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             cpu.r[5] = cpu.r[5].wrapping_sub(1); cpu.set_t(cpu.r[5] == 0);\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn shar_sign_extends_before_shift_and_sets_t_from_lsb() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x4221, 0x8C16_AFF0);
        assert_eq!(insn.op, Op::Shar);
        emit_insn(&insn, 0x8C16_AFF0, true, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c16aff0;\n\
             cpu.steps = cpu.steps.wrapping_add(1);\n\
             let shift_v = cpu.r[2]; cpu.set_t(shift_v & 1 != 0); cpu.r[2] = ((shift_v as i32) >> 1) as u32;\n\
             cpu.mem.tick_video(1);\n"
        );
    }

    #[test]
    fn unsupported_delay_slot_fault_reports_its_own_pc() {
        let function = Function {
            entry: 0x8C16_AEA4,
            blocks: vec![Block {
                addr: 0x8C16_AEA4,
                insns: vec![],
                end: End::Branch {
                    target: 0x8C16_AEA8,
                    cond: None,
                    fallthrough: 0x8C16_AEA8,
                    delay: Some(Insn {
                        op: Op::Unknown,
                        n: 0,
                        m: 0,
                        d: 0,
                        raw: 0xFFFF,
                    }),
                },
            }],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("cpu.aot_fault = Some(0x8c16aea6)"));
        assert!(generated.contains("cpu.mem.pc = 0x8c16aea6;"));
    }

    #[test]
    fn and_imm_masks_r0_with_unsigned_immediate() {
        let mut generated = String::new();
        emit_insn(&crate::sh4::decode::decode(0xc9f0, 0x1000), 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[0] &= 0xf0u32;\n");
    }

    #[test]
    fn or_imm_sets_r0_bits_with_unsigned_immediate() {
        let mut generated = String::new();
        emit_insn(&crate::sh4::decode::decode(0xcbf0, 0x1000), 0x1000, false, &mut generated);
        assert_eq!(generated, "cpu.mem.pc = 0x1000;\ncpu.r[0] |= 0xf0u32;\n");
    }

    #[test]
    fn mov_w_load_r0_sign_extends_indexed_halfword() {
        let mut generated = String::new();
        let insn = crate::sh4::decode::decode(0x001d, 0x8c18_651e);
        assert_eq!(insn.op, Op::MovWLoadR0);
        emit_insn(&insn, 0x8c18_651e, false, &mut generated);
        assert_eq!(
            generated,
            "cpu.mem.pc = 0x8c18651e;\ncpu.r[0] = cpu.mem.read16(cpu.r[1].wrapping_add(cpu.r[0])) as i16 as i32 as u32;\n"
        );
    }

    #[test]
    fn braf_uses_pc_plus_four_plus_register_and_preserves_pr() {
        let function = Function {
            entry: 0x8c18_6520,
            blocks: vec![Block {
                addr: 0x8c18_6520,
                insns: vec![],
                end: End::Braf {
                    reg: 0,
                    base: 0x8c18_6524,
                    delay: Some(Insn { op: Op::Nop, n: 0, m: 0, d: 0, raw: 0x0009 }),
                },
            }],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("let jump_target = 0x8c186524u32.wrapping_add(cpu.r[0]);"));
        assert!(generated.contains("cpu.pc = jump_target;"));
        assert!(generated.contains("cpu.mem.pc = 0x8c186522;"));
        assert!(!generated.contains("cpu.pr ="));
    }

    #[test]
    fn system_and_control_register_transfers_emit_direct_assignments() {
        let cases = [
            (0x032a_u16, "cpu.r[3] = cpu.pr;"),
            (0x040a_u16, "cpu.r[4] = cpu.mach;"),
            (0x0512_u16, "cpu.r[5] = cpu.gbr;"),
            (0x462a_u16, "cpu.pr = cpu.r[6];"),
            (0x470a_u16, "cpu.mach = cpu.r[7];"),
            (0x481a_u16, "cpu.macl = cpu.r[8];"),
            (0x491e_u16, "cpu.gbr = cpu.r[9];"),
            (0x4a2e_u16, "cpu.vbr = cpu.r[10];"),
        ];
        for (raw, expected) in cases {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x8c0d_6d28);
            emit_insn(&insn, 0x8c0d_6d28, false, &mut generated);
            assert!(
                generated.contains(expected),
                "raw 0x{raw:04x} ({:?}) emitted:\n{generated}",
                insn.op
            );
            assert!(
                !generated.contains("aot_fault"),
                "raw 0x{raw:04x} unexpectedly emitted aot_fault"
            );
        }
    }

    #[test]
    fn supports_op_matches_emitted_and_control_instructions() {
        assert!(super::supports_op(Op::MovReg, false));
        assert!(super::supports_op(Op::Bra, false));
        assert!(super::supports_op(Op::LdcSr, false));
        assert!(super::supports_op(Op::FcmpEq, false));
        assert!(super::supports_op(Op::LdcSsr, false));
        assert!(super::supports_op(Op::LdcSpc, false));
        assert!(super::supports_op(Op::StcLBank, false));
        assert!(super::supports_op(Op::LdcLBank, false));
        assert!(super::supports_op(Op::StcLSr, false));
        assert!(!super::supports_op(Op::Bsrf, false));
        assert!(!super::supports_op(Op::Unknown, false));
    }

    #[test]
    fn context_switch_and_fcmp_eq_opcodes_emit_without_aot_fault() {
        let cases = [
            (0xf534_u16, "dc::fpu::aot_fcmp_eq(cpu, 5, 3);"),
            (0x403e_u16, "cpu.ssr = cpu.r[0];"),
            (0x404e_u16, "cpu.spc = cpu.r[0];"),
            (0x4ff3_u16, "cpu.mem.write32(a, cpu.bank[7]);"),
            (0x4f87_u16, "cpu.bank[0] = cpu.mem.read32(a);"),
            (0x4f03_u16, "cpu.mem.write32(a, cpu.sr);"),
            (0x4f56_u16, "cpu.fpul = cpu.mem.read32(a);"),
        ];
        for (raw, expected) in cases {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x8c17_1f00);
            emit_insn(&insn, 0x8c17_1f00, false, &mut generated);
            assert!(
                generated.contains(expected),
                "raw 0x{raw:04x} ({:?}) emitted:\n{generated}",
                insn.op
            );
            assert!(
                !generated.contains("aot_fault"),
                "raw 0x{raw:04x} ({:?}) unexpectedly emitted aot_fault:\n{generated}",
                insn.op
            );
        }
    }

    #[test]
    fn unsupported_instruction_fails_closed_without_interpreter_fallback() {
        let function = Function {
            entry: 0x1000,
            blocks: vec![Block {
                addr: 0x1000,
                insns: vec![Insn { op: Op::Unknown, n: 0, m: 0, d: 0, raw: 0xffff }],
                end: End::Fallback { addr: 0x1000 },
            }],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("cpu.aot_fault = Some(0x1000)"));
        assert!(!generated.contains("cpu.exec_insn"));
    }

    #[test]
    fn entries_table_emits_const_slice_of_block_to_function_pointers() {
        let generated = super::entries_table(&[(0x8c01_0000, 0x8c01_0000), (0x8c01_0010, 0x8c01_0000)]);
        assert!(generated.contains("pub const ENTRIES: &[(u32, fn(&mut Cpu))] = &["));
        assert!(generated.contains("(0x8c010000, f_8c010000),"));
        assert!(generated.contains("(0x8c010010, f_8c010000),"));
    }

    #[test]
    fn emit_block_coalesces_step_and_video_tick_accounting_to_once_per_block() {
        let function = Function {
            entry: 0x8c01_0000,
            blocks: vec![Block {
                addr: 0x8c01_0000,
                insns: vec![
                    crate::sh4::decode::decode(0x6013, 0x8c01_0000), // mov r1, r0
                    crate::sh4::decode::decode(0x302C, 0x8c01_0002), // add r2, r0
                    crate::sh4::decode::decode(0x6303, 0x8c01_0004), // mov r0, r3
                ],
                end: End::Return {
                    delay: Some(crate::sh4::decode::decode(0x0009, 0x8c01_0008)),
                    from_exception: false,
                },
            }],
        };
        let generated = emit_function(&function);
        assert_eq!(generated.matches("cpu.steps = cpu.steps.wrapping_add(").count(), 1, "{generated}");
        assert!(generated.contains("cpu.steps = cpu.steps.wrapping_add(4);"), "{generated}");
        assert_eq!(generated.matches("cpu.mem.tick_video(").count(), 1, "{generated}");
        assert!(generated.contains("cpu.mem.tick_video(4);"), "{generated}");
    }

    #[test]
    fn emit_function_keeps_internal_loops_inside_function_with_irq_exit() {
        let function = Function {
            entry: 0x8c01_0000,
            blocks: vec![
                Block {
                    addr: 0x8c01_0000,
                    insns: vec![crate::sh4::decode::decode(0x4510, 0x8c01_0000)], // dt r5
                    end: End::Branch {
                        target: 0x8c01_0000,
                        cond: Some(false),
                        fallthrough: 0x8c01_0004,
                        delay: None,
                    },
                },
                Block {
                    addr: 0x8c01_0004,
                    insns: vec![],
                    end: End::Return { delay: None, from_exception: false },
                },
            ],
        };
        let generated = emit_function(&function);
        assert!(generated.contains("let mut budget: u32 = 128;"), "{generated}");
        assert!(generated.contains("if budget == 0 || cpu.mem.irq_pending()"), "{generated}");
        assert!(
            generated.contains("if take { cpu.pc = 0x8c010000; } else { cpu.pc = 0x8c010004; }"),
            "{generated}"
        );
    }

    #[test]
    fn race_path_audit_opcodes_emit_without_aot_fault() {
        let cases = [
            (0xCA01u16, "cpu.r[0] ^= 0x1u32;"),
            (0x264Du16, "cpu.r[6] = (cpu.r[4] << 16) | (cpu.r[6] >> 16);"),
            (0x0CC3u16, "cpu.mem.write32(cpu.r[12], cpu.r[0]);"),
            (0x2354u16, "cpu.mem.write8(cpu.r[3], cpu.r[5] as u8);"),
            (0x2735u16, "cpu.mem.write16(cpu.r[7], cpu.r[3] as u16);"),
            (0x0018u16, "cpu.set_t(true);"),
            (0x3545u16, "cpu.mach = (dmulu_p >> 32) as u32;"),
            (0x354Du16, "cpu.mach = (dmuls_p >> 32) as u32;"),
        ];
        for (raw, expected) in cases {
            let mut generated = String::new();
            let insn = crate::sh4::decode::decode(raw, 0x8c18_c410);
            emit_insn(&insn, 0x8c18_c410, false, &mut generated);
            assert!(
                generated.contains(expected),
                "raw 0x{raw:04x} ({:?}) emitted:\n{generated}",
                insn.op
            );
            assert!(
                !generated.contains("aot_fault"),
                "raw 0x{raw:04x} ({:?}) emitted aot_fault:\n{generated}",
                insn.op
            );
        }
    }
}
