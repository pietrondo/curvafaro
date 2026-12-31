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

