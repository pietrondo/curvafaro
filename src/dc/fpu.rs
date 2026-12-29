//! Istruzioni in virgola mobile dello SH-4.
//!
//! Il banco dei registri FR0-FR15 dipende da FPSCR.FR; la matrice di FTRV sta
//! sempre nel banco XF. In precisione doppia (FPSCR.PR) le operazioni usano le
//! coppie DRn = FR2n (parola bassa) + FR2n+1 (parola alta).

use super::cpu::{Cpu, Flow};
use crate::sh4::{Insn, Op};

const PR: u32 = 1 << 19; // precisione doppia
const SZ: u32 = 1 << 20; // trasferimenti a 64 bit
const FR: u32 = 1 << 21; // banco dei registri

#[inline(always)]
fn is_double(cpu: &Cpu) -> bool {
    cpu.fpscr & PR != 0
}
#[inline(always)]
fn is_wide(cpu: &Cpu) -> bool {
    cpu.fpscr & SZ != 0
}

#[inline(always)]
fn bank<'a>(cpu: &'a mut Cpu) -> &'a mut [u32; 16] {
    if cpu.fpscr & FR != 0 {
        &mut cpu.xf
    } else {
        &mut cpu.fr
    }
}

#[inline(always)]
fn transfer_bank(cpu: &mut Cpu, field: usize) -> &mut [u32; 16] {
    let active = cpu.fpscr & FR != 0;
    let alternate = is_wide(cpu) && field & 1 != 0;
    match (active, alternate) {
        (false, false) | (true, true) => &mut cpu.fr,
        (true, false) | (false, true) => &mut cpu.xf,
    }
}

pub fn aot_fsca(cpu: &mut Cpu, n: usize) {
    let base = n & 0xE;
    let angle = (cpu.fpul & 0xFFFF) as f32 * std::f32::consts::TAU / 65536.0;
    set_f(cpu, base, angle.sin());
    set_f(cpu, base + 1, angle.cos());
}

pub fn aot_fipr(cpu: &mut Cpu, n: usize) {
    let fv_n = n & 0xC;
    let fv_m = (n & 3) << 2;
    let mut sum = 0.0f64;
    for i in 0..4 {
        sum += (get_f(cpu, fv_n + i) as f64) * (get_f(cpu, fv_m + i) as f64);
    }
    set_f(cpu, fv_n + 3, sum as f32);
}

pub fn aot_ftrv(cpu: &mut Cpu, n: usize) {
    let fv_n = n & 0xC;
    let xmtrx = if cpu.fpscr & FR != 0 { cpu.fr } else { cpu.xf };
    let v: [f64; 4] = [
        get_f(cpu, fv_n) as f64,
        get_f(cpu, fv_n + 1) as f64,
        get_f(cpu, fv_n + 2) as f64,
        get_f(cpu, fv_n + 3) as f64,
    ];
    let mut out = [0.0f32; 4];
    for row in 0..4 {
        let mut acc = 0.0f64;
        for col in 0..4 {
            let xf = f32::from_bits(xmtrx[(col * 4 + row) & 15]) as f64;
            acc += xf * v[col];
        }
        out[row] = acc as f32;
    }
    for i in 0..4 {
        set_f(cpu, fv_n + i, out[i]);
    }
}

#[inline]
pub fn aot_fmov_load_rn(cpu: &mut Cpu, n: usize, m: usize) {
    let address = cpu.r[m];
    if is_wide(cpu) {
        let lo = cpu.mem.read32(address);
        let hi = cpu.mem.read32(address.wrapping_add(4));
        let b = transfer_bank(cpu, n);
        b[n & 14] = lo;
        b[(n & 14) + 1] = hi;
    } else {
        let value = cpu.mem.read32(address);
        transfer_bank(cpu, n)[n & 15] = value;
    }
}

#[inline]
pub fn aot_fmov_load_inc(cpu: &mut Cpu, n: usize, m: usize) {
    let address = cpu.r[m];
    if is_wide(cpu) {
        let lo = cpu.mem.read32(address);
        let hi = cpu.mem.read32(address.wrapping_add(4));
        let b = transfer_bank(cpu, n);
        b[n & 14] = lo;
        b[(n & 14) + 1] = hi;
        cpu.r[m] = address.wrapping_add(8);
    } else {
        let value = cpu.mem.read32(address);
        transfer_bank(cpu, n)[n & 15] = value;
        cpu.r[m] = address.wrapping_add(4);
    }
}

#[inline]
pub fn aot_fmov_load_r0(cpu: &mut Cpu, n: usize, m: usize) {
    let address = cpu.r[m].wrapping_add(cpu.r[0]);
    if is_wide(cpu) {
        let lo = cpu.mem.read32(address);
        let hi = cpu.mem.read32(address.wrapping_add(4));
        let b = transfer_bank(cpu, n);
        b[n & 14] = lo;
        b[(n & 14) + 1] = hi;
    } else {
        let value = cpu.mem.read32(address);
        transfer_bank(cpu, n)[n & 15] = value;
    }
}

#[inline]
pub fn aot_fmov_store_dec(cpu: &mut Cpu, n: usize, m: usize) {
    let size = if is_wide(cpu) { 8 } else { 4 };
    let address = cpu.r[n].wrapping_sub(size);
    cpu.r[n] = address;
    if is_wide(cpu) {
        let b = transfer_bank(cpu, m);
        let lo = b[m & 14];
        let hi = b[(m & 14) + 1];
        cpu.mem.write32(address, lo);
        cpu.mem.write32(address.wrapping_add(4), hi);
    } else {
        let value = transfer_bank(cpu, m)[m & 15];
        cpu.mem.write32(address, value);
    }
}

#[inline]
pub fn aot_fmov_store_r0(cpu: &mut Cpu, n: usize, m: usize) {
    let address = cpu.r[n].wrapping_add(cpu.r[0]);
    if is_wide(cpu) {
        let b = transfer_bank(cpu, m);
        let lo = b[m & 14];
        let hi = b[(m & 14) + 1];
        cpu.mem.write32(address, lo);
        cpu.mem.write32(address.wrapping_add(4), hi);
    } else {
        let value = transfer_bank(cpu, m)[m & 15];
        cpu.mem.write32(address, value);
    }
}

#[inline]
pub fn aot_fmov_store_rn(cpu: &mut Cpu, n: usize, m: usize) {
    let address = cpu.r[n];
    if is_wide(cpu) {
        let b = transfer_bank(cpu, m);
        let lo = b[m & 14];
        let hi = b[(m & 14) + 1];
        cpu.mem.write32(address, lo);
        cpu.mem.write32(address.wrapping_add(4), hi);
    } else {
        let value = transfer_bank(cpu, m)[m & 15];
        cpu.mem.write32(address, value);
    }
}

#[inline]
pub fn aot_fadd(cpu: &mut Cpu, n: usize, m: usize) {
    if is_double(cpu) {
        let (left, right) = (get_d(cpu, n), get_d(cpu, m));
        set_d(cpu, n, left + right);
    } else {
        let (left, right) = (get_f(cpu, n), get_f(cpu, m));
        set_f(cpu, n, left + right);
    }
}

#[inline]
pub fn aot_fdiv(cpu: &mut Cpu, n: usize, m: usize) {
    if is_double(cpu) {
        let (left, right) = (get_d(cpu, n), get_d(cpu, m));
        set_d(cpu, n, left / right);
    } else {
        let (left, right) = (get_f(cpu, n), get_f(cpu, m));
        set_f(cpu, n, left / right);
    }
}

#[inline]
pub fn aot_fmul(cpu: &mut Cpu, n: usize, m: usize) {
    if is_double(cpu) {
        let (left, right) = (get_d(cpu, n), get_d(cpu, m));
        set_d(cpu, n, left * right);
    } else {
        let (left, right) = (get_f(cpu, n), get_f(cpu, m));
        set_f(cpu, n, left * right);
    }
}

#[inline]
pub fn aot_fmac(cpu: &mut Cpu, n: usize, m: usize) {
    let (a, b, c) = (get_f(cpu, 0), get_f(cpu, m), get_f(cpu, n));
    set_f(cpu, n, a * b + c);
}

#[inline]
pub fn aot_fneg(cpu: &mut Cpu, n: usize) {
    if is_double(cpu) {
        let value = -get_d(cpu, n);
        set_d(cpu, n, value);
    } else {
        let value = -get_f(cpu, n);
        set_f(cpu, n, value);
    }
}

#[inline(always)]
fn get_f(cpu: &mut Cpu, i: usize) -> f32 {
    f32::from_bits(bank(cpu)[i & 15])
}

#[inline(always)]
fn set_f(cpu: &mut Cpu, i: usize, v: f32) {
    bank(cpu)[i & 15] = v.to_bits();
}

#[inline(always)]
fn get_d(cpu: &mut Cpu, i: usize) -> f64 {
    let b = bank(cpu);
    let lo = b[i & 14] as u64;
    let hi = b[(i & 14) + 1] as u64;
    f64::from_bits((hi << 32) | lo)
}

#[inline(always)]
fn set_d(cpu: &mut Cpu, i: usize, v: f64) {
    let bits = v.to_bits();
    let b = bank(cpu);
    b[i & 14] = bits as u32;
    b[(i & 14) + 1] = (bits >> 32) as u32;
}

#[inline(always)]
fn trunc_to_i32(v: f64) -> u32 {
    if v.is_nan() {
        0x7FFF_FFFF
    } else if v >= 2147483647.0 {
        0x7FFF_FFFF
    } else if v <= -2147483648.0 {
        0x8000_0000
    } else {
        (v as i32) as u32
    }
}

#[inline]
pub fn aot_fabs(cpu: &mut Cpu, n: usize) {
    if is_double(cpu) {
        let value = get_d(cpu, n).abs();
        set_d(cpu, n, value);
    } else {
        let value = get_f(cpu, n).abs();
        set_f(cpu, n, value);
    }
}

#[inline]
pub fn aot_fsqrt(cpu: &mut Cpu, n: usize) {
    if is_double(cpu) {
        let value = get_d(cpu, n).sqrt();
        set_d(cpu, n, value);
    } else {
        let value = get_f(cpu, n).sqrt();
        set_f(cpu, n, value);
    }
}

#[inline]
pub fn aot_fsrra(cpu: &mut Cpu, n: usize) {
    let value = 1.0 / get_f(cpu, n).sqrt();
    set_f(cpu, n, value);
}

#[inline]
pub fn aot_float(cpu: &mut Cpu, n: usize) {
    let v = cpu.fpul as i32;
    if is_double(cpu) && n % 2 == 0 {
        set_d(cpu, n, v as f64);
    } else {
        set_f(cpu, n, v as f32);
    }
}

#[inline]
pub fn aot_fcmp_eq(cpu: &mut Cpu, n: usize, m: usize) {
    let t = if is_double(cpu) {
        get_d(cpu, n) == get_d(cpu, m)
    } else {
        get_f(cpu, n) == get_f(cpu, m)
    };
    cpu.set_t(t);
}

#[inline]
pub fn aot_fcmp_gt(cpu: &mut Cpu, n: usize, m: usize) {
    let t = if is_double(cpu) {
        get_d(cpu, n) > get_d(cpu, m)
    } else {
        get_f(cpu, n) > get_f(cpu, m)
    };
    cpu.set_t(t);
}

#[inline]
pub fn aot_fmov_reg(cpu: &mut Cpu, n: usize, m: usize) {
    if is_wide(cpu) {
        let (lo, hi) = {
            let src = transfer_bank(cpu, m);
            (src[m & 14], src[(m & 14) + 1])
        };
        let dst = transfer_bank(cpu, n);
        dst[n & 14] = lo;
        dst[(n & 14) + 1] = hi;
    } else {
        let v = bank(cpu)[m & 15];
        bank(cpu)[n & 15] = v;
    }
}

#[inline]
pub fn aot_flds(cpu: &mut Cpu, n: usize) {
    cpu.fpul = bank(cpu)[n & 15];
}

#[inline]
pub fn aot_fsts(cpu: &mut Cpu, n: usize) {
    bank(cpu)[n & 15] = cpu.fpul;
}

#[inline]
pub fn aot_fsub(cpu: &mut Cpu, n: usize, m: usize) {
    if is_double(cpu) {
        let (a, b) = (get_d(cpu, n), get_d(cpu, m));
        set_d(cpu, n, a - b);
    } else {
        let (a, b) = (get_f(cpu, n), get_f(cpu, m));
        set_f(cpu, n, a - b);
    }
}

/// Converts the active FR/DR register to FPUL using the interpreter's existing
/// truncation behavior. FPU exception delivery is not modeled by this CPU yet.
#[inline]
pub fn aot_ftrc(cpu: &mut Cpu, n: usize) {
    let value = if is_double(cpu) {
        get_d(cpu, n)
    } else {
        get_f(cpu, n) as f64
    };
    cpu.fpul = trunc_to_i32(value);
}

pub fn exec(cpu: &mut Cpu, insn: &Insn) -> Flow {
    let n = insn.n as usize;
    let m = insn.m as usize;
    let dbl = is_double(cpu);

    match insn.op {
        Op::Fadd => aot_fadd(cpu, n, m),
        Op::Fdiv => aot_fdiv(cpu, n, m),
        Op::Fsub | Op::Fmul | Op::FcmpEq | Op::FcmpGt => {
            if dbl {
                let (a, b) = (get_d(cpu, n), get_d(cpu, m));
                match insn.op {
                    Op::Fsub => set_d(cpu, n, a - b),
                    Op::Fmul => set_d(cpu, n, a * b),
                    Op::FcmpEq => cpu.set_t(a == b),
                    _ => cpu.set_t(a > b),
                }
            } else {
                let (a, b) = (get_f(cpu, n), get_f(cpu, m));
                match insn.op {
                    Op::Fsub => set_f(cpu, n, a - b),
                    Op::Fmul => set_f(cpu, n, a * b),
                    Op::FcmpEq => cpu.set_t(a == b),
                    _ => cpu.set_t(a > b),
                }
            }
        }
        Op::Fneg => aot_fneg(cpu, n),
        Op::Fabs | Op::Fsqrt => {
            if dbl {
                let a = get_d(cpu, n);
                let r = match insn.op {
                    Op::Fabs => a.abs(),
                    _ => a.sqrt(),
                };
                set_d(cpu, n, r);
            } else {
                let a = get_f(cpu, n);
                let r = match insn.op {
                    Op::Fabs => a.abs(),
                    _ => a.sqrt(),
                };
                set_f(cpu, n, r);
            }
        }
        Op::Fsrra => {
            let a = get_f(cpu, n);
            set_f(cpu, n, 1.0 / a.sqrt());
        }
        Op::FmovLoadRn => {
            aot_fmov_load_rn(cpu, n, m);
        }
        Op::FmovLoadInc => {
            aot_fmov_load_inc(cpu, n, m);
        }
        Op::FmovLoadR0 => {
            aot_fmov_load_r0(cpu, n, m);
        }
        Op::FmovStoreRn => {
            aot_fmov_store_rn(cpu, n, m);
        }
        Op::FmovStoreDec => {
            aot_fmov_store_dec(cpu, n, m);
        }
        Op::FmovStoreR0 => {
            aot_fmov_store_r0(cpu, n, m);
        }
        Op::FmovReg => {
            aot_fmov_reg(cpu, n, m);
        }
        Op::Fldi0 => set_f(cpu, n, 0.0),
        Op::Fldi1 => set_f(cpu, n, 1.0),
        Op::Flds => cpu.fpul = bank(cpu)[n & 15],
        Op::Fsts => bank(cpu)[n & 15] = cpu.fpul,
        Op::Float => {
            let v = cpu.fpul as i32;
            if dbl && n % 2 == 0 {
                set_d(cpu, n, v as f64);
            } else {
                set_f(cpu, n, v as f32);
            }
        }
        Op::Ftrc => {
            aot_ftrc(cpu, n);
        }
        Op::Fmac => {
            let a = get_f(cpu, 0);
            let b = get_f(cpu, m);
            let c = get_f(cpu, n);
            set_f(cpu, n, a * b + c);
        }
        Op::Fipr => aot_fipr(cpu, n),
        Op::Ftrv => aot_ftrv(cpu, n),
        Op::Fsca => aot_fsca(cpu, n),
        Op::Fcnvds => {
            let v = get_d(cpu, n);
            cpu.fpul = (v as f32).to_bits();
        }
        Op::Fcnvsd => {
            let v = f32::from_bits(cpu.fpul);
            set_d(cpu, n, v as f64);
        }
        Op::Frchg => cpu.fpscr ^= FR,
        Op::Fschg => cpu.fpscr ^= SZ,
        Op::Fpchg => cpu.fpscr ^= PR,
        _ => {}
    }
    Flow::Next
}

#[cfg(test)]
mod fmov_pair_tests {
    use super::*;

    const SZ_BIT: u32 = 1 << 20;

    fn aot_block(cpu: &mut Cpu, insn: &Insn) {
        let (n, m) = (insn.n as usize, insn.m as usize);
        match insn.op {
            Op::Fadd => aot_fadd(cpu, n, m),
            Op::Fmul => aot_fmul(cpu, n, m),
            Op::Fdiv => aot_fdiv(cpu, n, m),
            Op::Fneg => aot_fneg(cpu, n),
            Op::FmovLoadRn => aot_fmov_load_rn(cpu, n, m),
            Op::FmovLoadInc => aot_fmov_load_inc(cpu, n, m),
            Op::FmovLoadR0 => aot_fmov_load_r0(cpu, n, m),
            Op::FmovStoreDec => aot_fmov_store_dec(cpu, n, m),
            Op::FmovStoreR0 => aot_fmov_store_r0(cpu, n, m),
            Op::FmovStoreRn => aot_fmov_store_rn(cpu, n, m),
            Op::Fldi0 => {
                if cpu.fpscr & FR != 0 { cpu.xf[n] = 0; } else { cpu.fr[n] = 0; }
            }
            Op::Fldi1 => {
                if cpu.fpscr & FR != 0 { cpu.xf[n] = 0x3F80_0000; } else { cpu.fr[n] = 0x3F80_0000; }
            }
            _ => panic!("unexpected FPU test instruction: {:?}", insn.op),
        }
    }

    #[test]
    fn generated_fmov_load_inc_matches_interpreter_and_updates_pointer_by_transfer_width() {
        let insn = crate::sh4::decode::decode(0xFDF9, 0x8C14_A1A2);
        assert_eq!(insn.op, Op::FmovLoadInc);
        for fpscr in [0, FR, SZ_BIT, FR | SZ_BIT] {
            let (mut reference, mut generated, _) = pair_fixture(insn.clone(), fpscr);
            for cpu in [&mut reference, &mut generated] {
                cpu.r[15] = 0x8C00_F2A0;
                cpu.mem.write32(0x8C00_F2A0, 0x1234_5678);
                cpu.mem.write32(0x8C00_F2A4, 0x9ABC_DEF0);
            }
            reference.exec_fpu(&insn);
            aot_block(&mut generated, &insn);
            assert_eq!(generated.r[15], 0x8C00_F2A0 + if fpscr & SZ_BIT != 0 { 8 } else { 4 });
            assert_eq!(generated.r[15], reference.r[15]);
            assert_eq!(generated.fr, reference.fr, "FPSCR={fpscr:#x}");
            assert_eq!(generated.xf, reference.xf, "FPSCR={fpscr:#x}");
        }
    }

    fn pair_fixture(insn: Insn, fpscr: u32) -> (Cpu, Cpu, Insn) {
        fn setup(cpu: &mut Cpu, fpscr: u32) {
            cpu.fpscr = fpscr;
            for i in 0..16 {
                cpu.fr[i] = 0x1000_0000 + i as u32;
                cpu.xf[i] = 0x2000_0000 + i as u32;
            }
            cpu.r[0] = 0x20;
            cpu.r[4] = 0x8C00_1000;
            cpu.r[5] = 0x8C00_2000;
            cpu.r[3] = 0x8C00_1000;
            cpu.mem.write32(0x8C00_1000, 0xA1A2_A3A4);
            cpu.mem.write32(0x8C00_1004, 0xB1B2_B3B4);
            cpu.mem.write32(0x8C00_1020, 0xA1A2_A3A4);
            cpu.mem.write32(0x8C00_1024, 0xB1B2_B3B4);
            cpu.mem.write32(0x8C00_2000, 0xC1C2_C3C4);
            cpu.mem.write32(0x8C00_2004, 0xD1D2_D3D4);
        }
        let mut interpreter = Cpu::new();
        let mut aot = Cpu::new();
        setup(&mut interpreter, fpscr);
        setup(&mut aot, fpscr);
        (interpreter, aot, insn)
    }

    #[test]
    fn generated_fmov_indexed_load_matches_interpreter_in_sz_modes_and_banks() {
        for (raw, fpscr, bank, index, width) in [
            (0xF346, 0, 0, 3, 4),
            (0xF346, SZ_BIT, 1, 2, 8),
            (0xF546, SZ_BIT, 1, 4, 8),
            (0xF346, SZ_BIT | FR, 0, 2, 8),
        ] {
            let insn = crate::sh4::decode::decode(raw, 0x1000);
            let (mut reference, mut generated, _) = pair_fixture(insn.clone(), fpscr);
            reference.exec_fpu(&insn);
            aot_block(&mut generated, &insn);
            let ref_bank = if bank == 0 { &reference.fr } else { &reference.xf };
            let got_bank = if bank == 0 { &generated.fr } else { &generated.xf };
            assert_eq!(got_bank, ref_bank);
            assert_eq!(generated.fr, reference.fr);
            assert_eq!(generated.xf, reference.xf);
            assert_eq!(generated.r, reference.r);
            assert_eq!(got_bank[index], 0xA1A2_A3A4);
            if width == 8 {
                assert_eq!(got_bank[index + 1], 0xB1B2_B3B4);
            }
        }
    }

    #[test]
    fn generated_fmov_indexed_store_selects_dr_or_xd_and_matches_interpreter() {
        for (raw, selected_on_fr0, low_index) in [(0xF447, 0, 4), (0xF457, 1, 4)] {
            for fpscr in [0, SZ_BIT, SZ_BIT | FR] {
                let insn = crate::sh4::decode::decode(raw, 0x1000);
                let (mut reference, mut generated, _) = pair_fixture(insn.clone(), fpscr);
                reference.exec_fpu(&insn);
                aot_block(&mut generated, &insn);
                assert_eq!(generated.r, reference.r);
                assert_eq!(generated.mem.read32(0x8C00_1020), reference.mem.read32(0x8C00_1020));
                if fpscr & SZ_BIT != 0 {
                    let active_fr = fpscr & FR == 0;
                    let selects_fr = active_fr == (selected_on_fr0 == 0);
                    let expected_base = if selects_fr { 0x1000_0000 } else { 0x2000_0000 };
                    assert_eq!(generated.mem.read32(0x8C00_1020), expected_base + low_index);
                    assert_eq!(generated.mem.read32(0x8C00_1024), expected_base + low_index + 1);
                }
                let expected_narrow = if raw & 0x10 == 0 { 0x1000_0004 } else { 0x1000_0005 };
                if fpscr & SZ_BIT == 0 {
                    assert_eq!(generated.mem.read32(0x8C00_1020), expected_narrow);
                    assert_eq!(generated.mem.read32(0x8C00_1024), 0xB1B2_B3B4);
                }
            }
        }
    }

    #[test]
    fn generated_fmov_store_dec_and_load_rn_preserve_pointer_and_pair_semantics() {
        let store = crate::sh4::decode::decode(0xF45B, 0x1000);
        for fpscr in [0, SZ_BIT] {
            let (mut reference, mut generated, _) = pair_fixture(store.clone(), fpscr);
            reference.exec_fpu(&store);
            aot_block(&mut generated, &store);
            assert_eq!(generated.r[4], 0x8C00_1000 - if fpscr & SZ_BIT != 0 { 8 } else { 4 });
            assert_eq!(generated.r, reference.r);
            if fpscr & SZ_BIT != 0 {
                assert_eq!(generated.mem.read32(0x8C00_0FF8), 0x2000_0004);
                assert_eq!(generated.mem.read32(0x8C00_0FFC), 0x2000_0005);
            } else {
                assert_eq!(generated.mem.read32(0x8C00_0FFC), 0x1000_0005);
                assert_eq!(generated.mem.read32(0x8C00_0FF8), 0);
            }
        }

        let load = crate::sh4::decode::decode(0xF548, 0x1002);
        for fpscr in [0, SZ_BIT] {
            let (mut reference, mut generated, _) = pair_fixture(load.clone(), fpscr);
            reference.exec_fpu(&load);
            aot_block(&mut generated, &load);
            assert_eq!(generated.fr, reference.fr);
            assert_eq!(generated.xf, reference.xf);
            if fpscr & SZ_BIT != 0 {
                assert_eq!(generated.xf[4], 0xA1A2_A3A4);
                assert_eq!(generated.xf[5], 0xB1B2_B3B4);
                assert_eq!(generated.fr[4], 0x1000_0004);
            } else {
                assert_eq!(generated.fr[5], 0xA1A2_A3A4);
                assert_eq!(generated.fr[4], 0x1000_0004);
            }
        }
    }

    #[test]
    fn fldi0_changes_only_selected_fr_and_preserves_pr_sz() {
        for fpscr in [0x0008_0000, 0x0038_0000, 0x0028_0000] {
            let mut cpu = Cpu::new();
            cpu.fpscr = fpscr;
            cpu.fr = [0x1111_1111; 16];
            cpu.xf = [0x2222_2222; 16];
            let insn = crate::sh4::decode::decode(0xF48D, 0x1000);
            exec(&mut cpu, &insn);
            assert_eq!(cpu.fpscr, fpscr);
            if fpscr & FR != 0 {
                assert_eq!(cpu.xf[4], 0);
                assert_eq!(cpu.fr[4], 0x1111_1111);
            } else {
                assert_eq!(cpu.fr[4], 0);
                assert_eq!(cpu.xf[4], 0x2222_2222);
            }
        }
    }

    #[test]
    fn generated_fadd_matches_interpreter_across_fr_pr_sz_modes() {
        let insn = crate::sh4::decode::decode(0xF460, 0x8C14_A528);
        assert_eq!(insn.op, Op::Fadd);
        for fpscr in [0, SZ_BIT, FR, FR | SZ_BIT, PR, FR | PR] {
            let mut reference = Cpu::new();
            let mut generated = Cpu::new();
            for cpu in [&mut reference, &mut generated] {
                cpu.fpscr = fpscr;
                cpu.fr = [0x1111_0000; 16];
                cpu.xf = [0x2222_0000; 16];
                if fpscr & PR != 0 {
                    set_d(cpu, 4, 1.5);
                    set_d(cpu, 6, 2.25);
                } else {
                    set_f(cpu, 4, 1.5);
                    set_f(cpu, 6, 2.25);
                }
            }
            reference.exec_fpu(&insn);
            aot_block(&mut generated, &insn);
            assert_eq!(generated.fr, reference.fr);
            assert_eq!(generated.xf, reference.xf);
            assert_eq!(generated.fpscr, fpscr);
            let result = if fpscr & FR != 0 { &generated.xf } else { &generated.fr };
            if fpscr & PR != 0 {
                assert_eq!(get_d(&mut generated, 4), 3.75);
            } else {
                assert_eq!(f32::from_bits(result[4]), 3.75);
            }
        }
    }

    #[test]
    fn generated_fmul_matches_interpreter_across_fr_pr_sz_modes() {
        let insn = crate::sh4::decode::decode(0xF342, 0x8C18_2932);
        assert_eq!(insn.op, Op::Fmul);
        for fpscr in [0, SZ_BIT, FR, FR | SZ_BIT, PR, FR | PR, PR | SZ_BIT, FR | PR | SZ_BIT] {
            let mut reference = Cpu::new();
            let mut generated = Cpu::new();
            for cpu in [&mut reference, &mut generated] {
                cpu.fpscr = fpscr;
                cpu.fr = [0x1111_0000; 16];
                cpu.xf = [0x2222_0000; 16];
                if fpscr & PR != 0 {
                    set_d(cpu, 3, 1.5);
                    set_d(cpu, 4, 2.0);
                } else {
                    set_f(cpu, 3, 1.5);
                    set_f(cpu, 4, 2.0);
                }
            }
            reference.exec_fpu(&insn);
            aot_block(&mut generated, &insn);
            assert_eq!(generated.fr, reference.fr, "FPSCR={fpscr:#x}");
            assert_eq!(generated.xf, reference.xf, "FPSCR={fpscr:#x}");
            assert_eq!(generated.fpscr, fpscr);
            let selected = if fpscr & FR != 0 { &generated.xf } else { &generated.fr };
            if fpscr & PR != 0 {
                assert_eq!(get_d(&mut generated, 3), 3.0);
            } else {
                assert_eq!(f32::from_bits(selected[3]), 3.0);
            }
        }
    }

    #[test]
    fn generated_fdiv_and_fneg_match_interpreter_across_fr_pr_sz_modes() {
        for (raw, negative) in [(0xF343, false), (0xF44D, true)] {
            let insn = crate::sh4::decode::decode(raw, 0x8C14_A542);
            for fpscr in [0, SZ_BIT, FR, FR | SZ_BIT, PR, FR | PR] {
                let mut reference = Cpu::new();
                let mut generated = Cpu::new();
                for cpu in [&mut reference, &mut generated] {
                    cpu.fpscr = fpscr;
                    cpu.fr = [0x1111_0000; 16];
                    cpu.xf = [0x2222_0000; 16];
                    if negative && fpscr & PR != 0 {
                        set_d(cpu, 4, 9.0);
                    } else if negative {
                        set_f(cpu, 4, 9.0);
                    } else if fpscr & PR != 0 {
                        set_d(cpu, 3, 9.0);
                        set_d(cpu, 4, 3.0);
                    } else {
                        set_f(cpu, 3, 9.0);
                        set_f(cpu, 4, 3.0);
                    }
                }
                reference.exec_fpu(&insn);
                aot_block(&mut generated, &insn);
                assert_eq!(generated.fr, reference.fr);
                assert_eq!(generated.xf, reference.xf);
                assert_eq!(generated.fpscr, fpscr);
                let selected = if fpscr & FR != 0 { &generated.xf } else { &generated.fr };
                let expected = if negative { -9.0f64 } else { 3.0f64 };
                if fpscr & PR != 0 {
                    assert_eq!(get_d(&mut generated, if negative { 4 } else { 3 }), expected);
                } else {
                    assert_eq!(f32::from_bits(selected[if negative { 4 } else { 3 }]), expected as f32);
                }
            }
        }
    }

    #[test]
    fn generated_fmov_store_rn_matches_interpreter_for_single_and_pair_modes() {
        let insn = crate::sh4::decode::decode(0xF34A, 0x8C14_A558);
        for fpscr in [0, SZ_BIT, SZ_BIT | FR] {
            let (mut reference, mut generated, _) = pair_fixture(insn.clone(), fpscr);
            reference.exec_fpu(&insn);
            aot_block(&mut generated, &insn);
            assert_eq!(generated.r, reference.r);
            if fpscr & SZ_BIT != 0 {
                let base = if fpscr & FR == 0 { 0x1000_0000 } else { 0x2000_0000 };
                assert_eq!(generated.mem.read32(0x8C00_1000), base + 4);
                assert_eq!(generated.mem.read32(0x8C00_1004), base + 5);
            } else {
                assert_eq!(generated.mem.read32(0x8C00_1000), 0x1000_0004);
                assert_eq!(generated.mem.read32(0x8C00_1004), 0xB1B2_B3B4);
            }
        }
    }

    #[test]
    fn generated_fldi1_matches_interpreter_and_preserves_fpscr() {
        for fpscr in [0, SZ_BIT, FR, FR | SZ_BIT, PR, FR | PR] {
            let insn = crate::sh4::decode::decode(0xF49D, 0x8C14_A526);
            let mut reference = Cpu::new();
            let mut generated = Cpu::new();
            for cpu in [&mut reference, &mut generated] {
                cpu.fpscr = fpscr;
                cpu.fr = [0x1111_0000; 16];
                cpu.xf = [0x2222_0000; 16];
            }
            reference.exec_fpu(&insn);
            aot_block(&mut generated, &insn);
            assert_eq!(generated.fr, reference.fr);
            assert_eq!(generated.xf, reference.xf);
            assert_eq!(generated.fpscr, fpscr);
            if fpscr & FR != 0 {
                assert_eq!(generated.xf[4], 0x3F80_0000);
                assert_eq!(generated.fr[4], 0x1111_0000);
            } else {
                assert_eq!(generated.fr[4], 0x3F80_0000);
                assert_eq!(generated.xf[4], 0x2222_0000);
            }
        }
    }

    #[test]
    fn generated_ftrc_matches_interpreter_and_preserves_fpscr_for_single_and_double() {
        let insn = crate::sh4::decode::decode(0xF33D, 0x8C18_2934);
        assert_eq!(insn.op, Op::Ftrc);
        for fpscr in [0, FR, PR, FR | PR] {
            let mut reference = Cpu::new();
            let mut generated = Cpu::new();
            for cpu in [&mut reference, &mut generated] {
                cpu.fpscr = fpscr;
                cpu.fr = [0xA5A5_5A5A; 16];
                cpu.xf = [0x5A5A_A5A5; 16];
                if fpscr & PR != 0 {
                    set_d(cpu, 3, -17.875);
                } else {
                    set_f(cpu, 3, -17.875);
                }
            }
            reference.exec_fpu(&insn);
            aot_ftrc(&mut generated, 3);
            assert_eq!(generated.fpul, (-17i32) as u32, "FPSCR={fpscr:#x}");
            assert_eq!(generated.fpscr, fpscr);
            assert_eq!(generated.fr, reference.fr, "FPSCR={fpscr:#x}");
            assert_eq!(generated.xf, reference.xf, "FPSCR={fpscr:#x}");
            assert_eq!(generated.fpul, reference.fpul, "FPSCR={fpscr:#x}");
        }
    }
}

#[cfg(test)]
mod float_tests {
    use super::*;

    #[test]
    fn aot_float_fcmp_gt_and_fmov_reg_follow_sh4_semantics() {
        let mut cpu = Cpu::new();
        cpu.fpscr = 0;
        cpu.fpul = (-7i32) as u32;
        aot_float(&mut cpu, 3);
        assert_eq!(cpu.fr[3], (-7.0f32).to_bits());

        set_f(&mut cpu, 4, 0.0);
        aot_fcmp_gt(&mut cpu, 3, 4);
        assert!(!cpu.t());

        aot_fmov_reg(&mut cpu, 5, 3);
        assert_eq!(cpu.fr[5], cpu.fr[3]);

        cpu.fr[6] = 0xDEAD_BEEF;
        aot_flds(&mut cpu, 6);
        assert_eq!(cpu.fpul, 0xDEAD_BEEF);

        cpu.fpul = 0x1234_5678;
        aot_fsts(&mut cpu, 7);
        assert_eq!(cpu.fr[7], 0x1234_5678);

        set_f(&mut cpu, 8, 5.0);
        set_f(&mut cpu, 9, 2.0);
        aot_fsub(&mut cpu, 8, 9);
        assert_eq!(get_f(&mut cpu, 8), 3.0);

        cpu.fpul = 0x4000;
        aot_fsca(&mut cpu, 10);
        assert!((get_f(&mut cpu, 10) - 1.0).abs() < 1e-6);
        assert!(get_f(&mut cpu, 11).abs() < 1e-6);
    }

    #[test]
    fn interpreter_fmov_store_rn_and_reg_handle_wide_xd_banks() {
        let mut cpu = Cpu::new();
        cpu.fpscr = SZ;
        cpu.fr[2] = 0x1122_3344;
        cpu.fr[3] = 0x5566_7788;
        cpu.xf[4] = 0x99AA_BBCC;
        cpu.xf[5] = 0xDDEE_FF00;
        cpu.r[8] = 0x8C00_4000;
        cpu.r[9] = 0x8C00_4010;

        // FMOV DR2, @R8 (0xF82A)
        let store_dr = crate::sh4::decode::decode(0xF82A, 0x8C01_0000);
        assert_eq!(store_dr.op, Op::FmovStoreRn);
        exec(&mut cpu, &store_dr);
        assert_eq!(cpu.mem.read32(0x8C00_4000), 0x1122_3344);
        assert_eq!(cpu.mem.read32(0x8C00_4004), 0x5566_7788);

        // FMOV XD4, @R9 (0xF95A -> m=5 means alternate bank XD4)
        let store_xd = crate::sh4::decode::decode(0xF95A, 0x8C01_0002);
        assert_eq!(store_xd.op, Op::FmovStoreRn);
        exec(&mut cpu, &store_xd);
        assert_eq!(cpu.mem.read32(0x8C00_4010), 0x99AA_BBCC);
        assert_eq!(cpu.mem.read32(0x8C00_4014), 0xDDEE_FF00);

        // FMOV XD4, DR6 (0xF74C -> n=7 XD6, m=4 DR4) and FMOV DR2, XD4 (0xF25C)
        let dr_to_xd = crate::sh4::decode::decode(0xF72C, 0x8C01_0004);
        assert_eq!(dr_to_xd.op, Op::FmovReg);
        exec(&mut cpu, &dr_to_xd);
        assert_eq!(cpu.xf[6], 0x1122_3344);
        assert_eq!(cpu.xf[7], 0x5566_7788);

        let xd_to_dr = crate::sh4::decode::decode(0xF25C, 0x8C01_0006);
        assert_eq!(xd_to_dr.op, Op::FmovReg);
        exec(&mut cpu, &xd_to_dr);
        assert_eq!(cpu.fr[2], 0x99AA_BBCC);
        assert_eq!(cpu.fr[3], 0xDDEE_FF00);
    }

    #[test]
    fn aot_fcmp_eq_matches_single_double_and_nan() {
        let mut cpu = Cpu::new();
        set_f(&mut cpu, 5, 3.5);
        set_f(&mut cpu, 3, 3.5);
        aot_fcmp_eq(&mut cpu, 5, 3);
        assert!(cpu.t());

        set_f(&mut cpu, 3, -3.5);
        aot_fcmp_eq(&mut cpu, 5, 3);
        assert!(!cpu.t());

        set_f(&mut cpu, 5, f32::NAN);
        set_f(&mut cpu, 3, f32::NAN);
        aot_fcmp_eq(&mut cpu, 5, 3);
        assert!(!cpu.t());

        cpu.fpscr = PR;
        set_d(&mut cpu, 4, 12.25);
        set_d(&mut cpu, 6, 12.25);
        aot_fcmp_eq(&mut cpu, 4, 6);
        assert!(cpu.t());
    }

    #[test]
    fn frchg_fschg_fpchg_toggle_fpscr_mode_bits() {
        let mut cpu = Cpu::new();
        cpu.fpscr = 0;

        exec(&mut cpu, &crate::sh4::decode::decode(0xF3FD, 0x8C01_0000));
        assert_eq!(cpu.fpscr, SZ);
        exec(&mut cpu, &crate::sh4::decode::decode(0xF3FD, 0x8C01_0002));
        assert_eq!(cpu.fpscr, 0);

        exec(&mut cpu, &crate::sh4::decode::decode(0xFBFD, 0x8C01_0004));
        assert_eq!(cpu.fpscr, FR);
        exec(&mut cpu, &crate::sh4::decode::decode(0xFBFD, 0x8C01_0006));
        assert_eq!(cpu.fpscr, 0);

        exec(&mut cpu, &crate::sh4::decode::decode(0xF7FD, 0x8C01_0008));
        assert_eq!(cpu.fpscr, PR);
        exec(&mut cpu, &crate::sh4::decode::decode(0xF7FD, 0x8C01_000A));
        assert_eq!(cpu.fpscr, 0);
    }

    #[test]
    fn fipr_computes_dot_product_of_encoded_fv_m_and_fv_n() {
        let mut cpu = Cpu::new();
        // FV0 = [1, 2, 3, 4], FV4 = [5, 6, 7, 8], FV8 = [2, 0, -1, 3]
        for (i, v) in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 2.0, 0.0, -1.0, 3.0]
            .into_iter()
            .enumerate()
        {
            cpu.fr[i] = v.to_bits();
        }
        // FIPR FV4, FV0: 1111_0001_1110_1101 = 0xF1ED (nn=0 -> FV0, mm=1 -> FV4)
        // Dot = 1*5 + 2*6 + 3*7 + 4*8 = 70.0 -> FR3
        exec(&mut cpu, &crate::sh4::decode::decode(0xF1ED, 0x8C01_0000));
        assert_eq!(f32::from_bits(cpu.fr[3]), 70.0);

        // FIPR FV8, FV4: 1111_0110_1110_1101 = 0xF6ED (nn=1 -> FV4, mm=2 -> FV8)
        // Dot = 5*2 + 6*0 + 7*(-1) + 8*3 = 27.0 -> FR7
        exec(&mut cpu, &crate::sh4::decode::decode(0xF6ED, 0x8C01_0002));
        assert_eq!(f32::from_bits(cpu.fr[7]), 27.0);
    }

    #[test]
    fn ftrv_transforms_encoded_fv_using_alternate_bank_for_both_fr_states() {
        for fpscr in [0u32, FR] {
            let mut cpu = Cpu::new();
            cpu.fpscr = fpscr;
            // Column-major 4x4 translation + scale matrix in background bank (XMTRX):
            // col0 = [2, 0, 0, 0], col1 = [0, 3, 0, 0], col2 = [0, 0, 4, 0], col3 = [10, 20, 30, 1]
            let m = [
                2.0f32, 0.0, 0.0, 0.0,
                0.0, 3.0, 0.0, 0.0,
                0.0, 0.0, 4.0, 0.0,
                10.0, 20.0, 30.0, 1.0,
            ];
            let (fg, bg) = if fpscr & FR == 0 {
                (&mut cpu.fr, &mut cpu.xf)
            } else {
                (&mut cpu.xf, &mut cpu.fr)
            };
            for i in 0..16 {
                bg[i] = m[i].to_bits();
            }
            // Input FV4 = [1, 2, 3, 1]
            fg[4] = 1.0f32.to_bits();
            fg[5] = 2.0f32.to_bits();
            fg[6] = 3.0f32.to_bits();
            fg[7] = 1.0f32.to_bits();

            // FTRV XMTRX, FV4 = 1111_0101_1111_1101 = 0xF5FD
            exec(&mut cpu, &crate::sh4::decode::decode(0xF5FD, 0x8C01_0000));
            let fg = if fpscr & FR == 0 { &cpu.fr } else { &cpu.xf };
            assert_eq!(f32::from_bits(fg[4]), 12.0, "fpscr={fpscr:#x}");
            assert_eq!(f32::from_bits(fg[5]), 26.0, "fpscr={fpscr:#x}");
            assert_eq!(f32::from_bits(fg[6]), 42.0, "fpscr={fpscr:#x}");
            assert_eq!(f32::from_bits(fg[7]), 1.0, "fpscr={fpscr:#x}");
        }
    }
}
