//! Generatore di codice Rust dal codice SH-4: è il cuore della ricompilazione
//! statica. Le istruzioni più frequenti diventano codice nativo in linea, le
//! altre chiamano l'esecutore dell'interprete, così il risultato è sempre
//! corretto anche dove la traduzione non è ancora specializzata.

use super::decode::{Insn, Op};
use super::discover::{End, Function};

fn emit_insn(i: &Insn, out: &mut String) {
    let (n, m, d) = (i.n, i.m, i.d);
    // l'immediato come lo vede l'hardware: 32 bit senza segno
    let du = d as u32;
    let line = match i.op {
        Op::MovBLoadRn => format!("cpu.r[{n}] = cpu.mem.read8(cpu.r[{m}]) as i8 as i32 as u32;"),
        Op::MovWLoadRn => format!("cpu.r[{n}] = cpu.mem.read16(cpu.r[{m}]) as i16 as i32 as u32;"),
        Op::MovLLoadRn => format!("cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}]);"),
        Op::MovBStoreRn => format!("cpu.mem.write8(cpu.r[{n}], cpu.r[{m}] as u8);"),
        Op::MovWStoreRn => format!("cpu.mem.write16(cpu.r[{n}], cpu.r[{m}] as u16);"),
        Op::MovLStoreRn => format!("cpu.mem.write32(cpu.r[{n}], cpu.r[{m}]);"),
        Op::MovLLoadInc => format!(
            "cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}]); cpu.r[{m}] = cpu.r[{m}].wrapping_add(4);"
        ),
        Op::MovLStoreDec => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(4); cpu.mem.write32(cpu.r[{n}], cpu.r[{m}]);"
        ),
        Op::MovLLoadDisp => format!("cpu.r[{n}] = cpu.mem.read32(cpu.r[{m}].wrapping_add({du:#x}u32));"),
        Op::MovLStoreDisp => format!("cpu.mem.write32(cpu.r[{n}].wrapping_add({du:#x}u32), cpu.r[{m}]);"),
        Op::MovImm => format!("cpu.r[{n}] = {du:#x}u32;"),
        Op::MovReg => format!("cpu.r[{n}] = cpu.r[{m}];"),
        Op::MovLLoadPc => format!("cpu.r[{n}] = cpu.mem.read32({du:#x}u32);"),
        Op::MovWLoadPc => format!("cpu.r[{n}] = cpu.mem.read16({du:#x}u32) as i16 as i32 as u32;"),
        Op::Add => format!("cpu.r[{n}] = cpu.r[{n}].wrapping_add(cpu.r[{m}]);"),
        Op::AddImm => format!("cpu.r[{n}] = cpu.r[{n}].wrapping_add({du:#x}u32);"),
        Op::Sub => format!("cpu.r[{n}] = cpu.r[{n}].wrapping_sub(cpu.r[{m}]);"),
        Op::And => format!("cpu.r[{n}] &= cpu.r[{m}];"),
        Op::Or => format!("cpu.r[{n}] |= cpu.r[{m}];"),
        Op::Xor => format!("cpu.r[{n}] ^= cpu.r[{m}];"),
        Op::Not => format!("cpu.r[{n}] = !cpu.r[{m}];"),
        Op::Neg => format!("cpu.r[{n}] = (cpu.r[{m}] as i32).wrapping_neg() as u32;"),
        Op::CmpEq => format!("cpu.set_t(cpu.r[{n}] == cpu.r[{m}]);"),
        Op::CmpGe => format!("cpu.set_t((cpu.r[{n}] as i32) >= (cpu.r[{m}] as i32));"),
        Op::CmpGt => format!("cpu.set_t((cpu.r[{n}] as i32) > (cpu.r[{m}] as i32));"),
        Op::CmpHi => format!("cpu.set_t(cpu.r[{n}] > cpu.r[{m}]);"),
        Op::CmpHs => format!("cpu.set_t(cpu.r[{n}] >= cpu.r[{m}]);"),
        Op::CmpEqImm => format!("cpu.set_t(cpu.r[0] == {du:#x}u32);"),
        Op::CmpPl => format!("cpu.set_t((cpu.r[{n}] as i32) > 0);"),
        Op::CmpPz => format!("cpu.set_t((cpu.r[{n}] as i32) >= 0);"),
        Op::Shll => format!("cpu.r[{n}] <<= 1;"),
        Op::Shlr => format!("cpu.r[{n}] >>= 1;"),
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
        Op::StsLPr => format!(
            "cpu.r[{n}] = cpu.r[{n}].wrapping_sub(4); cpu.mem.write32(cpu.r[{n}], cpu.pr);"
        ),
        Op::LdsLPr => format!(
            "cpu.pr = cpu.mem.read32(cpu.r[{n}]); cpu.r[{n}] = cpu.r[{n}].wrapping_add(4);"
        ),
        Op::Nop => String::new(),
        _ => format!(
            "let _ = cpu.exec_insn(&sh4::Insn {{ op: sh4::Op::{:?}, n: {n}, m: {m}, d: {d}, raw: {} }});",
            i.op, i.raw
        ),
    };
    out.push_str(&line);
    out.push('\n');
}

fn emit_block(b: &super::discover::Block, out: &mut String) {
    for insn in &b.insns {
        emit_insn(insn, out);
    }
    let delay = |out: &mut String, d: &Option<Insn>| {
        if let Some(d) = d {
            emit_insn(d, out);
        }
    };
    match &b.end {
        End::Fallthrough { next } => out.push_str(&format!("pc = {next:#x};\n")),
        End::Branch { target, cond: None, delay: d, .. } => {
            delay(out, d);
            out.push_str(&format!("pc = {target:#x};\n"));
        }
        End::Branch { target, cond: Some(want_t), fallthrough, delay: d } => {
            out.push_str(&format!("let take = cpu.t() == {want_t};\n"));
            delay(out, d);
            out.push_str(&format!(
                "if take {{ pc = {target:#x}; }} else {{ pc = {fallthrough:#x}; }}\n"
            ));
        }
        End::Call { target, ret, delay: d } => {
            out.push_str(&format!("cpu.pr = {ret:#x};\n"));
            delay(out, d);
            out.push_str(&format!("cpu.call_target({target:#x}, {ret:#x});\npc = {ret:#x};\n"));
        }
        End::CallReg { reg, ret, delay: d } => {
            // il bersaglio si legge prima del delay slot, come fa l'hardware
            out.push_str(&format!("let call_target = cpu.r[{reg}];\ncpu.pr = {ret:#x};\n"));
            delay(out, d);
            out.push_str(&format!("cpu.call_target(call_target, {ret:#x});\npc = {ret:#x};\n"));
        }
        End::Return { delay: d, from_exception: false } => {
            delay(out, d);
            out.push_str("cpu.pc = cpu.pr;\nreturn;\n");
        }
        End::Return { delay: d, from_exception: true } => {
            delay(out, d);
            out.push_str("cpu.sr = cpu.ssr;\ncpu.pc = cpu.spc;\nreturn;\n");
        }
        End::Indirect { reg, delay: d } => {
            out.push_str(&format!("let jump_target = cpu.r[{reg}];\n"));
            delay(out, d);
            out.push_str("pc = jump_target;\n");
        }
        End::Fallback { addr } => {
            out.push_str(&format!("cpu.pc = {addr:#x};\nreturn;\n"));
        }
    }
}

/// Il testo di una funzione tradotta.
pub fn emit_function(f: &Function) -> String {
    let name = format!("f_{:08x}", f.entry);
    let mut out = String::new();
    out.push_str(&format!("pub fn {name}(cpu: &mut Cpu) {{\n"));
    out.push_str(&format!("    let mut pc: u32 = {:#x};\n", f.entry));
    out.push_str("    loop {\n        match pc {\n");
    for b in &f.blocks {
        out.push_str(&format!("            {:#x}u32 => {{\n", b.addr));
        let mut body = String::new();
        emit_block(b, &mut body);
        for line in body.lines() {
            out.push_str("                ");
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("            }\n");
    }
    out.push_str("            _ => { cpu.pc = pc; return; }\n");
    out.push_str("        }\n    }\n}\n\n");
    out
}

/// L'intestazione di un modulo di codice tradotto.
pub fn header() -> String {
    let mut out = String::new();
    out.push_str("// Generato dal traduttore SH-4 → Rust. Non modificare a mano.\n");
    out.push_str("#![allow(dead_code, unused_imports, unused_mut, unused_parens)]\n");
    out.push_str("use crate::dc::Cpu;\nuse crate::sh4;\n\n");
    out
}

/// La tabella che dall'indirizzo porta alla funzione tradotta.
pub fn lookup(entries: &[u32]) -> String {
    let mut out = String::new();
    out.push_str("pub fn lookup(addr: u32) -> Option<fn(&mut Cpu)> {\n    match addr {\n");
    for e in entries {
        out.push_str(&format!("        {e:#x} => Some(f_{e:08x}),\n"));
    }
    out.push_str("        _ => None,\n    }\n}\n");
    out
}
