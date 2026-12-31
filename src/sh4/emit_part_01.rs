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

