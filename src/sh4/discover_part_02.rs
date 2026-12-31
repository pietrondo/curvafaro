/// Cerca gli ingressi delle funzioni senza un elenco esterno: chiamate dirette
/// (`bsr`), chiamate indirette il cui indirizzo viene caricato subito prima
/// (`mov.l @(disp,PC),rN` + `jsr @rN` o `jmp @rN`) e il prologo tipico SH-4
/// (`mov.l r14,@-r15` + `sts.l pr,@-r15`). E' una scoperta statica, quindi
/// possono comparire candidati falsi: restano codice mai chiamato.
pub fn scan_seeds(image: &[u8], base: u32, limit: usize) -> Vec<u32> {
    let mut seeds: BTreeSet<u32> = BTreeSet::new();
    let word = |off: usize| -> Option<u16> {
        if off + 1 < image.len() {
            Some(u16::from_le_bytes([image[off], image[off + 1]]))
        } else {
            None
        }
    };
    let mut off = 0usize;
    while off + 1 < image.len() {
        let w = u16::from_le_bytes([image[off], image[off + 1]]);
        let addr = base.wrapping_add(off as u32);
        let insn = decode(w, addr);

        if insn.op == Op::Bsr && code_address(image, base, insn.d as u32) {
            seeds.insert(insn.d as u32);
        }
        let is_callee_push = |op: u16| (op & 0xFF0F) == 0x2F06 && ((op >> 4) & 0xF) >= 8;
        let is_sp_alloc = |op: u16| (op & 0xFF80) == 0x7F80;
        let prev_is_prologue = off >= 2
            && word(off - 2).is_some_and(|p| p == 0x4F22 || is_callee_push(p));
        if !prev_is_prologue {
            if let Some(next) = word(off + 2) {
                let after_rts = (off >= 4 && word(off - 4) == Some(0x000B))
                    || (off >= 6 && word(off - 2) == Some(0x0009) && word(off - 6) == Some(0x000B));
                let is_mova = (next & 0xFF00) == 0xC700;
                // Large stack frame prologue: `sts.l pr,@-r15; mov.w/l @(disp,pc),r0; add r0,r15`
                // (e.g. `0x8c0a9344` in License selection).
                let is_large_sp_alloc = matches!(next & 0xFF00, 0x9000 | 0xD000)
                    && word(off + 4) == Some(0x3F0C);
                // `sts.l pr,@-r15` followed by `fmov.s @r0,frN` or `mov.l @(disp,rM),rN`
                // immediately after `rts; <delay>` (e.g. `0x8c140a24`, `0x8c16908e`).
                let is_fmov_or_disp_load = after_rts
                    && (((next & 0xF0FF) == 0xF008) || ((next & 0xF000) == 0x5000));
                // GCC-scheduled callee-saved push followed by another push or
                // `sts.l pr,@-r15` two instructions later (e.g. `0x8c140a14`,
                // `0x8c1bd360`, `0x8c193e90`).
                let next2_is_push_or_pr =
                    word(off + 4).is_some_and(|n2| n2 == 0x4F22 || is_callee_push(n2));
                // SH-4 instructions are 16-bit aligned, so functions start at
                // both 4-byte (`...0/4/8/c`) and 2-byte (`...2/6/a/e`) offsets
                // (e.g. `0x8c0ad866`: `sts.l pr,@-r15; add #-8,r15`, or
                // `0x8c02318c`: `sts.l pr,@-r15; mova @(disp,pc),r0`).
                if (w == 0x4F22
                    && (is_sp_alloc(next)
                        || is_callee_push(next)
                        || is_mova
                        || is_large_sp_alloc
                        || is_fmov_or_disp_load))
                    || (is_callee_push(w)
                        && (next == 0x4F22 || is_callee_push(next) || next2_is_push_or_pr))
                {
                    seeds.insert(addr);
                }
                // Leaf functions without `sts.l pr`: `add #-N,r15` followed by
                // `mov r15,rN` (`0x6_F3`), `mov.l rN,@r15` (`0x2F_2`), or
                // `mov.l rN,@(disp,r15)` (`0x1F__`) right after `rts; nop` or
                // a P1 literal pool word (e.g. `0x8c0a89a0`, `0x8c0a89ba`,
                // `0x8c09978c`, `0x8c09b970`, `0x8c09b97c`).
                let after_literal = off % 4 == 0
                    && off >= 2
                    && word(off - 2).is_some_and(|p| (p & 0xFF00) == 0x8C00);
                let mov_from_sp = (next & 0xF0FF) == 0x60F3;
                let mov_to_sp = (next & 0xFF0F) == 0x2F02;
                let mov_to_sp_disp = (next & 0xFF00) == 0x1F00;
                if is_sp_alloc(w) && (mov_from_sp || mov_to_sp || mov_to_sp_disp) && (after_rts || after_literal) {
                    seeds.insert(addr);
                }
                // Callee-saved push immediately after `rts; <delay>`, even when
                // GCC schedules another instruction before the next push
                // (e.g. `0x8c151256`: `mov.l r14,@-r15; mov #4,r0; mov.l r13,@-r15`).
                if after_rts && is_callee_push(w) {
                    seeds.insert(addr);
                }
                // Tiny 2-instruction leaf helpers immediately after `rts; <delay>`:
                // e.g. `add r5,r4; rts; mov.w r6,@r4` at `0x8c196292`.
                if after_rts
                    && next == 0x000B
                    && w != 0x0009
                    && w != 0x0000
                    && (w & 0xFF00) != 0x8C00
                    && insn.op != Op::Unknown
                {
                    seeds.insert(addr);
                }
            }
        }
        if insn.op == Op::MovLLoadPc {
            if let Some(next) = word(off + 2) {
                let transfer = decode(next, addr.wrapping_add(2));
                if matches!(transfer.op, Op::Jsr | Op::Jmp) && transfer.n == insn.n {
                    if let Some(target) = literal_target(image, base, insn.d as u32) {
                        seeds.insert(target);
                    }
                }
            }
        }
        if seeds.len() >= limit {
            break;
        }
        off += 2;
    }
    seeds.into_iter().collect()
}

#[cfg(test)]
mod tests {
    include!("discover_inner_01.rs");
    include!("discover_inner_02.rs");
}
