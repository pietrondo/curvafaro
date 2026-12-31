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
    include!("emit_inner_01.rs");
    include!("emit_inner_02.rs");
}
