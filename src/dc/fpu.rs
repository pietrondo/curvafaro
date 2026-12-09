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

fn is_double(cpu: &Cpu) -> bool {
    cpu.fpscr & PR != 0
}
fn is_wide(cpu: &Cpu) -> bool {
    cpu.fpscr & SZ != 0
}

fn bank<'a>(cpu: &'a mut Cpu) -> &'a mut [u32; 16] {
    if cpu.fpscr & FR != 0 {
        &mut cpu.xf
    } else {
        &mut cpu.fr
    }
}

fn get_f(cpu: &mut Cpu, i: usize) -> f32 {
    f32::from_bits(bank(cpu)[i & 15])
}

fn set_f(cpu: &mut Cpu, i: usize, v: f32) {
    bank(cpu)[i & 15] = v.to_bits();
}

fn get_d(cpu: &mut Cpu, i: usize) -> f64 {
    let b = bank(cpu);
    let lo = b[(i & 14)] as u64;
    let hi = b[(i & 14) + 1] as u64;
    f64::from_bits((hi << 32) | lo)
}

fn set_d(cpu: &mut Cpu, i: usize, v: f64) {
    let bits = v.to_bits();
    let b = bank(cpu);
    b[i & 14] = bits as u32;
    b[(i & 14) + 1] = (bits >> 32) as u32;
}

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

pub fn exec(cpu: &mut Cpu, insn: &Insn) -> Flow {
    let n = insn.n as usize;
    let m = insn.m as usize;
    let dbl = is_double(cpu);

    match insn.op {
        Op::Fadd | Op::Fsub | Op::Fmul | Op::Fdiv | Op::FcmpEq | Op::FcmpGt => {
            if dbl {
                let (a, b) = (get_d(cpu, n), get_d(cpu, m));
                match insn.op {
                    Op::Fadd => set_d(cpu, n, a + b),
                    Op::Fsub => set_d(cpu, n, a - b),
                    Op::Fmul => set_d(cpu, n, a * b),
                    Op::Fdiv => set_d(cpu, n, a / b),
                    Op::FcmpEq => cpu.set_t(a == b),
                    _ => cpu.set_t(a > b),
                }
            } else {
                let (a, b) = (get_f(cpu, n), get_f(cpu, m));
                match insn.op {
                    Op::Fadd => set_f(cpu, n, a + b),
                    Op::Fsub => set_f(cpu, n, a - b),
                    Op::Fmul => set_f(cpu, n, a * b),
                    Op::Fdiv => set_f(cpu, n, a / b),
                    Op::FcmpEq => cpu.set_t(a == b),
                    _ => cpu.set_t(a > b),
                }
            }
        }
        Op::Fneg | Op::Fabs | Op::Fsqrt => {
            if dbl {
                let a = get_d(cpu, n);
                let r = match insn.op {
                    Op::Fneg => -a,
                    Op::Fabs => a.abs(),
                    _ => a.sqrt(),
                };
                set_d(cpu, n, r);
            } else {
                let a = get_f(cpu, n);
                let r = match insn.op {
                    Op::Fneg => -a,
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
            let a = cpu.r[m];
            if is_wide(cpu) {
                let lo = cpu.mem.read32(a);
                let hi = cpu.mem.read32(a.wrapping_add(4));
                let b = bank(cpu);
                b[n & 14] = lo;
                b[(n & 14) + 1] = hi;
            } else {
                let v = cpu.mem.read32(a);
                bank(cpu)[n & 15] = v;
            }
        }
        Op::FmovLoadInc => {
            let a = cpu.r[m];
            let v = cpu.mem.read32(a);
            bank(cpu)[n & 15] = v;
            cpu.r[m] = a.wrapping_add(4);
        }
        Op::FmovLoadR0 => {
            let a = cpu.r[m].wrapping_add(cpu.r[0]);
            let v = cpu.mem.read32(a);
            bank(cpu)[n & 15] = v;
        }
        Op::FmovStoreRn => {
            let a = cpu.r[n];
            let v = bank(cpu)[m & 15];
            cpu.mem.write32(a, v);
        }
        Op::FmovStoreDec => {
            let a = cpu.r[n].wrapping_sub(4);
            cpu.r[n] = a;
            let v = bank(cpu)[m & 15];
            cpu.mem.write32(a, v);
        }
        Op::FmovStoreR0 => {
            let a = cpu.r[n].wrapping_add(cpu.r[0]);
            let v = bank(cpu)[m & 15];
            cpu.mem.write32(a, v);
        }
        Op::FmovReg => {
            if is_wide(cpu) {
                let b = bank(cpu);
                b[n & 14] = b[m & 14];
                b[(n & 14) + 1] = b[(m & 14) + 1];
            } else {
                let v = bank(cpu)[m & 15];
                bank(cpu)[n & 15] = v;
            }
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
            let v = if dbl && n % 2 == 0 {
                get_d(cpu, n) as f64
            } else {
                get_f(cpu, n) as f64
            };
            cpu.fpul = trunc_to_i32(v);
        }
        Op::Fmac => {
            let a = get_f(cpu, 0);
            let b = get_f(cpu, m);
            let c = get_f(cpu, n);
            set_f(cpu, n, a * b + c);
        }
        Op::Fipr => {
            // prodotto scalare di due quadrivettori, risultato in FR[n+3]
            let mut sum = 0.0f32;
            for i in 0..4 {
                sum += get_f(cpu, n + i) * get_f(cpu, m + i);
            }
            set_f(cpu, n + 3, sum);
        }
        Op::Ftrv => {
            let v: [f32; 4] = [
                get_f(cpu, n),
                get_f(cpu, n + 1),
                get_f(cpu, n + 2),
                get_f(cpu, n + 3),
            ];
            let mut out = [0.0f32; 4];
            for row in 0..4 {
                let mut acc = 0.0f32;
                for col in 0..4 {
                    let xf = f32::from_bits(cpu.xf[(col * 4 + row) & 15]);
                    acc += xf * v[col];
                }
                out[row] = acc;
            }
            for i in 0..4 {
                set_f(cpu, n + i, out[i]);
            }
        }
        Op::Fsca => {
            let angle = (cpu.fpul & 0xFFFF) as f32 * std::f32::consts::TAU / 65536.0;
            set_f(cpu, n, angle.sin());
            set_f(cpu, n + 1, angle.cos());
        }
        Op::Fcnvds => {
            let v = get_d(cpu, n);
            cpu.fpul = (v as f32).to_bits();
        }
        Op::Fcnvsd => {
            let v = f32::from_bits(cpu.fpul);
            set_d(cpu, n, v as f64);
        }
        Op::Frchg | Op::Fschg | Op::Fpchg => {}
        _ => {}
    }
    Flow::Next
}
