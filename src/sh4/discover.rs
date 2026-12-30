//! Scoperta delle funzioni e dei blocchi di base nel codice SH-4.

use super::decode::{decode, Insn, Op};
use std::collections::{BTreeSet, VecDeque};

pub struct Function {
    pub entry: u32,
    pub blocks: Vec<Block>,
}

pub struct Block {
    pub addr: u32,
    /// Istruzioni normali del blocco, senza quella di controllo finale.
    pub insns: Vec<Insn>,
    pub end: End,
}

pub enum End {
    /// Salto: `cond` è Some(true) per bt/bt.s, Some(false) per bf/bf.s.
    Branch {
        target: u32,
        cond: Option<bool>,
        fallthrough: u32,
        delay: Option<Insn>,
    },
    /// Chiamata a funzione con indirizzo noto (bsr).
    Call {
        target: u32,
        ret: u32,
        delay: Option<Insn>,
    },
    /// Chiamata indiretta (jsr @rN).
    CallReg {
        reg: u8,
        ret: u32,
        delay: Option<Insn>,
    },
    /// Ritorno: rts torna a PR, rte ripristina SR e torna a SPC.
    Return {
        delay: Option<Insn>,
        from_exception: bool,
    },
    /// Salto indiretto (jmp @rN).
    Indirect { reg: u8, delay: Option<Insn> },
    /// Salto PC-relativo indiretto (`braf @rN`).
    Braf { reg: u8, base: u32, delay: Option<Insn> },
    /// Controllo non tradotto (bsrf, trapa): riparte l'interprete da lì.
    Fallback { addr: u32 },
    /// Il blocco finisce senza salto: si prosegue all'indirizzo indicato.
    Fallthrough { next: u32 },
}

/// Tutte le istruzioni che possono cambiare il program counter.
fn is_control(op: Op) -> bool {
    matches!(
        op,
        Op::Bra
            | Op::Bsr
            | Op::Bt
            | Op::Bf
            | Op::BtS
            | Op::BfS
            | Op::Jmp
            | Op::Jsr
            | Op::Braf
            | Op::Bsrf
            | Op::Rts
            | Op::Rte
            | Op::Trapa
    )
}

fn word_at(image: &[u8], addr: u32, base: u32) -> Option<u16> {
    let off = addr.checked_sub(base)? as usize;
    let bytes = image.get(off..)?.get(..2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn code_address(image: &[u8], base: u32, addr: u32) -> bool {
    addr & 1 == 0 && word_at(image, addr, base).is_some()
}

fn literal_target(image: &[u8], base: u32, slot: u32) -> Option<u32> {
    let off = slot.checked_sub(base)? as usize;
    let bytes = image.get(off..)?.get(..4)?.try_into().ok()?;
    let target = u32::from_le_bytes(bytes);
    code_address(image, base, target).then_some(target)
}

type LiteralFacts = [BTreeSet<u32>; 16];

fn empty_literal_facts() -> LiteralFacts {
    std::array::from_fn(|_| BTreeSet::new())
}

/// True when the instruction leaves `reg` untouched, so a literal target
/// held in it is still valid afterwards. Every opcode is classified by the
/// general-purpose registers it really writes: an opcode missing from this
/// list would drop every pending literal target.
fn preserves_literal_reg(insn: &Insn, reg: u8) -> bool {
    match insn.op {
        // Writes one destination register.
        Op::MovReg | Op::MovImm | Op::AddImm | Op::Add => insn.n != reg,
        Op::MovLLoadPc | Op::MovWLoadPc | Op::MovLLoadDisp | Op::MovBLoadRn
        | Op::MovWLoadRn | Op::MovLLoadRn => insn.n != reg,
        Op::MovBLoadInc | Op::MovWLoadInc | Op::MovLLoadInc => insn.n != reg && insn.m != reg,
        Op::MovBLoadR0 | Op::MovWLoadR0 | Op::MovLLoadR0 => insn.n != reg,
        Op::MovBLoadDispR0 | Op::MovWLoadDispR0 => reg != 0,
        Op::MovBLoadGbr | Op::MovWLoadGbr | Op::MovLLoadGbr => reg != 0,
        Op::MovBStoreDec | Op::MovWStoreDec | Op::MovLStoreDec => insn.n != reg,
        Op::MovA => reg != 0,
        // Writes R0 only.
        Op::And | Op::AndB | Op::Or | Op::OrB | Op::Xor | Op::XorB | Op::Tas => reg != 0,
        Op::AndImm | Op::OrImm | Op::XorImm => reg != 0,
        // Writes R0 and R1.
        Op::Addc | Op::Addv | Op::Sub | Op::Subc | Op::Subv | Op::Neg | Op::Negc
        | Op::Not | Op::Extsb | Op::Extsw | Op::Extub | Op::Extuw | Op::SwapB
        | Op::SwapW | Op::MulL | Op::MulsW | Op::MuluW | Op::DmulsL | Op::DmuluL
        | Op::MacL | Op::MacW | Op::Div0s | Op::Div0u | Op::Div1 | Op::Shll
        | Op::Shlr | Op::Shll2 | Op::Shlr2 | Op::Shll8 | Op::Shlr8 | Op::Shll16
        | Op::Shlr16 | Op::Shal | Op::Shar | Op::Rotl | Op::Rotr | Op::Rotcl
        | Op::Rotcr | Op::Shad | Op::Shld => reg != 0 && reg != 1,
        Op::Xtrct => reg != 1 && reg != 2,
        // Stores, tests, comparisons, branches and system instructions write
        // no general-purpose register.
        Op::MovLStoreRn | Op::MovLStoreDisp | Op::MovBStoreRn | Op::MovWStoreRn
        | Op::MovBStoreDispR0 | Op::MovWStoreDispR0 | Op::MovBStoreGbr
        | Op::MovWStoreGbr | Op::MovLStoreGbr | Op::MovBStoreR0 | Op::MovWStoreR0
        | Op::MovLStoreR0 | Op::Tst | Op::TstImm | Op::TstB | Op::CmpEq
        | Op::CmpGe | Op::CmpGt | Op::CmpHi | Op::CmpHs | Op::CmpStr | Op::CmpEqImm
        | Op::CmpPl | Op::CmpPz | Op::Dt | Op::Bra | Op::Bsr | Op::Bt | Op::Bf
        | Op::BtS | Op::BfS | Op::Jmp | Op::Jsr | Op::Braf | Op::Bsrf | Op::Rts
        | Op::Rte | Op::LdcSr | Op::LdcGbr | Op::LdcVbr | Op::LdcSsr | Op::LdcSpc
        | Op::LdcDbr | Op::LdcBank | Op::LdcLSr | Op::LdcLGbr | Op::LdcLVbr
        | Op::LdcLSsr | Op::LdcLSpc | Op::LdcLSgr | Op::LdcLDbr | Op::LdcLBank
        | Op::StcSr | Op::StcGbr | Op::StcVbr | Op::StcSsr | Op::StcSpc
        | Op::StcSgr | Op::StcDbr | Op::StcBank | Op::StcLSr | Op::StcLGbr
        | Op::StcLVbr | Op::StcLSsr | Op::StcLSpc | Op::StcLSgr
        | Op::StcLBank | Op::StsLDbr | Op::LdsLDbr | Op::LdsMach | Op::LdsMacl
        | Op::LdsPr | Op::LdsFpul | Op::LdsFpscr | Op::LdsLMach | Op::LdsLMacl
        | Op::LdsLPr | Op::LdsLFpul | Op::LdsLFpscr | Op::StsMach | Op::StsMacl
        | Op::StsPr | Op::StsFpul | Op::StsFpscr | Op::StsLMach | Op::StsLMacl
        | Op::StsLPr | Op::StsLFpul | Op::StsLFpscr | Op::Clrt | Op::Sett
        | Op::Clrs | Op::Sets | Op::Clrmac | Op::Nop | Op::Sleep | Op::Ldtlb
        | Op::Synco | Op::Pref | Op::Ocbi | Op::Ocbp | Op::Ocbwb | Op::Icbi
        | Op::Movca | Op::Movua | Op::Trapa | Op::Movt => true,
        // FPU operations leave GPRs unchanged except the address-update forms.
        Op::FmovLoadInc => insn.m != reg,
        Op::FmovStoreDec => insn.n != reg,
        Op::Fadd | Op::Fsub | Op::Fmul | Op::Fdiv | Op::FcmpEq | Op::FcmpGt
        | Op::FmovLoadRn | Op::FmovLoadR0 | Op::FmovStoreRn | Op::FmovStoreR0
        | Op::FmovReg | Op::Fldi0 | Op::Fldi1 | Op::Flds | Op::Fsts | Op::Float
        | Op::Ftrc | Op::Fneg | Op::Fabs | Op::Fsqrt | Op::Fsrra | Op::Fmac
        | Op::Fipr | Op::Ftrv | Op::Fsca | Op::Fcnvds | Op::Fcnvsd | Op::Frchg
        | Op::Fschg | Op::Fpchg => true,
        // Do not infer preservation across unmodelled GPR writes.
        _ => false,
    }
}

fn transfer_literal_facts(image: &[u8], base: u32, insns: &[Insn], facts: &mut LiteralFacts) {
    for insn in insns {
        for reg in 0..16 {
            if insn.op == Op::MovLLoadPc && insn.n == reg as u8 {
                facts[reg].clear();
                if let Some(target) = literal_target(image, base, insn.d as u32) {
                    facts[reg].insert(target);
                }
            } else if preserves_literal_reg(insn, reg as u8) {
            } else {
                facts[reg].clear();
            }
        }
    }
}

fn block_literal_target(image: &[u8], base: u32, block: &Block, reg: u8) -> Option<u32> {
    let mut facts = empty_literal_facts();
    transfer_literal_facts(image, base, &block.insns, &mut facts);
    (facts[reg as usize].len() == 1).then(|| *facts[reg as usize].first().unwrap())
}

fn merge_literal_facts(current: &mut Option<LiteralFacts>, incoming: LiteralFacts) -> bool {
    let Some(current) = current else {
        *current = Some(incoming);
        return true;
    };

    let mut changed = false;
    for (known, next) in current.iter_mut().zip(incoming) {
        for target in next {
            changed |= known.insert(target);
        }
    }
    changed
}

fn block_literal_facts(image: &[u8], base: u32, function: &Function) -> Vec<Option<LiteralFacts>> {
    let block_indices: std::collections::BTreeMap<_, _> = function
        .blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.addr, index))
        .collect();
    let Some(&entry_index) = block_indices.get(&function.entry) else {
        return vec![None; function.blocks.len()];
    };

    let mut incoming = vec![None; function.blocks.len()];
    incoming[entry_index] = Some(empty_literal_facts());
    let mut queue = VecDeque::from([entry_index]);

    while let Some(index) = queue.pop_front() {
        let Some(mut out) = incoming[index].clone() else { continue };
        let block = &function.blocks[index];
        transfer_literal_facts(image, base, &block.insns, &mut out);
        let mut edges = Vec::new();
        match &block.end {
            End::Branch { target, cond, fallthrough, delay } => {
                if let Some(delay) = delay {
                    transfer_literal_facts(image, base, std::slice::from_ref(delay), &mut out);
                }
                edges.push(*target);
                if cond.is_some() {
                    edges.push(*fallthrough);
                }
            }
            End::Call { ret, .. } | End::CallReg { ret, .. } => {
                // SH-4 ABI: R8-R14 are callee-saved, so a literal target held in
                // one of them still holds after the call. R0-R7 are
                // caller-saved and do not survive it.
                for reg in 0..8 {
                    out[reg].clear();
                }
                out[15].clear();
                edges.push(*ret);
            }
            End::Fallthrough { next } => edges.push(*next),
            End::Indirect { .. }
            | End::Braf { .. }
            | End::Return { .. }
            | End::Fallback { .. } => {}
        }

        for address in edges {
            let Some(&next_index) = block_indices.get(&address) else { continue };
            if merge_literal_facts(&mut incoming[next_index], out.clone()) {
                queue.push_back(next_index);
            }
        }
    }

    function
        .blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let mut facts = incoming[index].clone()?;
            transfer_literal_facts(image, base, &block.insns, &mut facts);
            Some(facts)
        })
        .collect()
}

fn nop() -> Insn {
    Insn {
        op: Op::Nop,
        n: 0,
        m: 0,
        d: 0,
        raw: 0x0009,
    }
}

/// Recognizes the narrow SH-4 bounded switch shape used by a signed word table:
/// `cmp/hs` + `bf`, `shll`, `mova`, indexed `mov.w`, then `braf @r0`.
/// The bound is loaded from a PC-relative word; arbitrary BRAF values are not
/// scanned or guessed.
fn bounded_braf_table_targets(image: &[u8], base: u32, pc: u32, reg: u8) -> Vec<u32> {
    if reg != 0 {
        return Vec::new();
    }
    let insn_at = |delta: u32| {
        let address = pc.checked_sub(delta)?;
        Some(decode(word_at(image, address, base)?, address))
    };

    let Some(load_index) = insn_at(2) else { return Vec::new() };
    let Some(load_table) = insn_at(4) else { return Vec::new() };
    let Some(move_index) = insn_at(6) else { return Vec::new() };
    let Some(scale_index) = insn_at(8) else { return Vec::new() };
    let Some(guard) = insn_at(14) else { return Vec::new() };
    let Some(compare) = insn_at(16) else { return Vec::new() };
    let Some(load_bound) = insn_at(18) else { return Vec::new() };

    let is_cmp_hs = compare.op == Op::CmpHs;
    let is_cmp_hi = compare.op == Op::CmpHi;
    if load_index.op != Op::MovWLoadR0
        || load_index.n != 0
        || load_table.op != Op::MovA
        || move_index.op != Op::MovReg
        || move_index.m != 0
        || move_index.n != load_index.m
        || scale_index.op != Op::Shll
        || scale_index.n != 0
        || guard.op != Op::Bf
        || guard.d as u32 != pc.wrapping_sub(8)
        || !(is_cmp_hs || is_cmp_hi)
        || compare.n != 0
        || compare.m != load_bound.n
        || !matches!(load_bound.op, Op::MovWLoadPc | Op::MovImm)
    {
        return Vec::new();
    }

    let raw_bound: i32 = match load_bound.op {
        Op::MovWLoadPc => {
            let Some(b) = word_at(image, load_bound.d as u32, base).map(|bound| bound as i16 as i32) else {
                return Vec::new();
            };
            b
        }
        Op::MovImm => load_bound.d,
        _ => return Vec::new(),
    };
    if raw_bound < 0 || (is_cmp_hs && raw_bound == 0) {
        return Vec::new();
    }
    let count = (if is_cmp_hi { raw_bound + 1 } else { raw_bound }) as usize;
    if count > image.len() / 2 {
        return Vec::new();
    }
    let table = load_table.d as u32;
    let Some(table_offset) = table.checked_sub(base).map(|offset| offset as usize) else {
        return Vec::new();
    };
    let Some(table_end) = count
        .checked_mul(2)
        .and_then(|byte_len| table_offset.checked_add(byte_len))
    else {
        return Vec::new();
    };
    if image.get(table_offset..table_end).is_none() {
        return Vec::new();
    }
    let branch_base = pc.wrapping_add(4);
    (0..count)
        .filter_map(|index| {
            let slot = table.checked_add((index as u32).checked_mul(2)?)?;
            let offset = word_at(image, slot, base)? as i16 as i32;
            let target = branch_base.wrapping_add(offset as u32);
            code_address(image, base, target).then_some(target)
        })
        .collect()
}

/// Costruisce i blocchi di una funzione a partire dal suo ingresso.
pub fn build_function(image: &[u8], base: u32, entry: u32, max_blocks: usize) -> Function {
    let mut blocks: Vec<Block> = Vec::new();
    let mut seen: BTreeSet<u32> = BTreeSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    queue.push_back(entry);

    while let Some(start) = queue.pop_front() {
        if blocks.len() >= max_blocks || !seen.insert(start) {
            continue;
        }
        let mut addr = start;
        let mut insns: Vec<Insn> = Vec::new();
        let end = loop {
            let Some(word) = word_at(image, addr, base) else {
                break End::Fallthrough { next: addr };
            };
            let insn = decode(word, addr);
            if !is_control(insn.op) {
                insns.push(insn);
                addr += 2;
                if insns.len() > 4096 {
                    break End::Fallthrough { next: addr };
                }
                continue;
            }
            // il delay slot c'è solo per le istruzioni che lo usano davvero
            let delayed = insn.op.is_delayed();
            let delay = if delayed {
                let d = addr + 2;
                Some(
                    word_at(image, d, base)
                        .map(|w| decode(w, d))
                        .unwrap_or_else(nop),
                )
            } else {
                None
            };
            let ret = if delayed { addr + 4 } else { addr + 2 };
            if matches!(insn.op, Op::Bsr | Op::Jsr) && code_address(image, base, ret) {
                queue.push_back(ret);
            }
            break match insn.op {
                Op::Bra => {
                    queue.push_back(insn.d as u32);
                    End::Branch {
                        target: insn.d as u32,
                        cond: None,
                        fallthrough: ret,
                        delay,
                    }
                }
                Op::Bt | Op::BtS => {
                    queue.push_back(insn.d as u32);
                    queue.push_back(ret);
                    End::Branch {
                        target: insn.d as u32,
                        cond: Some(true),
                        fallthrough: ret,
                        delay,
                    }
                }
                Op::Bf | Op::BfS => {
                    queue.push_back(insn.d as u32);
                    queue.push_back(ret);
                    End::Branch {
                        target: insn.d as u32,
                        cond: Some(false),
                        fallthrough: ret,
                        delay,
                    }
                }
                Op::Bsr => End::Call {
                    target: insn.d as u32,
                    ret,
                    delay,
                },
                Op::Jsr => End::CallReg {
                    reg: insn.n,
                    ret,
                    delay,
                },
                Op::Jmp => End::Indirect { reg: insn.n, delay },
                Op::Braf => {
                    for target in bounded_braf_table_targets(image, base, addr, insn.n) {
                        queue.push_back(target);
                    }
                    End::Braf { reg: insn.n, base: addr.wrapping_add(4), delay }
                }
                Op::Rts => End::Return {
                    delay,
                    from_exception: false,
                },
                Op::Rte => End::Return {
                    delay,
                    from_exception: true,
                },
                _ => End::Fallback { addr },
            };
        };
        blocks.push(Block {
            addr: start,
            insns,
            end,
        });
    }
    Function { entry, blocks }
}

/// Follows direct calls and indirect calls or jumps with literal-pool targets.
pub fn discover_from(
    image: &[u8],
    base: u32,
    seeds: &[u32],
    max_functions: usize,
) -> Vec<Function> {
    let mut entries: BTreeSet<u32> = BTreeSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    let mut reachable: VecDeque<u32> = VecDeque::new();
    let mut queued_reachable: BTreeSet<u32> = BTreeSet::new();
    let mut translated: BTreeSet<u32> = BTreeSet::new();
    for s in seeds {
        if code_address(image, base, *s) && entries.insert(*s) {
            queue.push_back(*s);
        }
    }
    let mut functions = Vec::new();

    while let Some(start) = reachable.pop_front().or_else(|| queue.pop_front()) {
        if functions.len() >= max_functions {
            break;
        }
        if !translated.insert(start) {
            continue;
        }
        let f = build_function(image, base, start, 400);
        let literal_facts = block_literal_facts(image, base, &f);
        for (index, b) in f.blocks.iter().enumerate() {
            let targets: Vec<u32> = match b.end {
                End::Call { target, .. } if code_address(image, base, target) => vec![target],
                End::CallReg { reg, .. } | End::Indirect { reg, .. } => literal_facts[index]
                    .as_ref()
                    .map(|facts| facts[reg as usize].iter().copied().collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            for target in targets {
                // Follow validated edges before spending the budget on unvisited seeds.
                if !translated.contains(&target) && queued_reachable.insert(target) {
                    reachable.push_back(target);
                }
            }
        }
        functions.push(f);
    }
    functions
}

/// Scopre le funzioni raggiungibili da un solo ingresso.
pub fn discover(image: &[u8], base: u32, entry: u32, max_functions: usize) -> Vec<Function> {
    discover_from(image, base, &[entry], max_functions)
}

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
    use super::{block_literal_facts, block_literal_target, build_function, discover, discover_from, scan_seeds, End};

    const BASE: u32 = 0x8C01_0000;

    fn image(words: &[u16]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    #[test]
    fn braf_discovery_records_rn_and_pc_plus_four_base() {
        let data = image(&[0x0023, 0x0009, 0x0009, 0x0009]);
        let function = build_function(&data, BASE, BASE, 8);
        assert!(matches!(
            function.blocks[0].end,
            End::Braf { reg: 0, base, delay: Some(_) } if base == BASE + 4
        ));
    }

    #[test]
    fn braf_discovery_adds_bounded_switch_targets_and_call_continuations() {
        // A guarded two-entry switch: CMP/HS + BF bounds the index, then the
        // code scales it, loads a signed word offset, and dispatches via BRAF.
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0x910A; // MOV.W @(PC,disp),R1; bound literal at BASE+0x18
        words[1] = 0x3012; // CMP/HS R1,R0; BF below is taken for index < bound
        words[2] = 0x8B01; // BF BASE+0x0A (switch dispatch)
        words[3] = 0xA023; // BRA BASE+0x50 (out-of-range path)
        words[4] = 0x0009; // BRA delay slot
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0,R1
        words[7] = 0xC704; // MOVA BASE+0x20,R0
        words[8] = 0x001D; // MOV.W @(R0,R1),R0
        words[9] = 0x0023; // BRAF @R0; target base = BASE+0x16
        words[10] = 0x0009; // delay slot
        words[12] = 2; // table bound
        words[16] = 0x001A; // BASE+0x16 -> BASE+0x30
        words[17] = 0x002A; // BASE+0x16 -> BASE+0x40
        words[24] = 0x420B; // first case: JSR @R2
        words[25] = 0x0009; // delay slot
        words[26] = 0x000B; // post-call continuation: RTS
        words[27] = 0x0009; // delay slot
        words[32] = 0x6333; // second case: MOV R3,R3
        words[33] = 0x000B; // RTS
        words[34] = 0x0009; // delay slot
        words[40] = 0x000B; // out-of-range path RTS
        words[41] = 0x0009; // delay slot

        let function = build_function(&image(&words), BASE, BASE, 64);
        let has_block = |addr| function.blocks.iter().any(|block| block.addr == addr);
        assert!(has_block(BASE + 0x30), "first table case must be discovered");
        assert!(has_block(BASE + 0x34), "JSR continuation must be discovered");
        assert!(has_block(BASE + 0x40), "second table case must be discovered");
    }

    #[test]
    fn braf_discovery_rejects_non_positive_signed_switch_bound() {
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0x910A; // MOV.W @(PC,disp),R1; signed bound literal at BASE+0x18
        words[1] = 0x3012; // CMP/HS R1,R0
        words[2] = 0x8B01; // BF BASE+0x0A (switch dispatch)
        words[3] = 0xA023; // BRA BASE+0x50 (out-of-range path)
        words[4] = 0x0009; // BRA delay slot
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0,R1
        words[7] = 0xC704; // MOVA BASE+0x20,R0
        words[8] = 0x001D; // MOV.W @(R0,R1),R0
        words[9] = 0x0023; // BRAF @R0; target base = BASE+0x16
        words[10] = 0x0009; // delay slot
        words[12] = 0xFFFF; // MOV.W sign-extends this to -1, not a 65535-entry table
        words[16] = 0x001A; // Would target BASE+0x30 if misread as unsigned
        words[24] = 0x000B; // RTS at the misleading table target
        words[25] = 0x0009; // delay slot
        words[40] = 0x000B; // out-of-range path RTS
        words[41] = 0x0009; // delay slot

        let function = build_function(&image(&words), BASE, BASE, 64);
        assert!(
            !function.blocks.iter().any(|block| block.addr == BASE + 0x30),
            "a non-positive signed bound must not enumerate table entries"
        );
    }

    #[test]
    fn braf_discovery_rejects_switch_table_truncated_after_valid_entry() {
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0x910A; // MOV.W @(PC,disp),R1; bound literal at BASE+0x18
        words[1] = 0x3012; // CMP/HS R1,R0
        words[2] = 0x8B01; // BF BASE+0x0A (switch dispatch)
        words[3] = 0xA023; // BRA BASE+0x50 (out-of-range path)
        words[4] = 0x0009; // BRA delay slot
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0,R1
        words[7] = 0xC711; // MOVA BASE+0x54,R0 (table has only two words left)
        words[8] = 0x001D; // MOV.W @(R0,R1),R0
        words[9] = 0x0023; // BRAF @R0; target base = BASE+0x16
        words[10] = 0x0009; // delay slot
        words[12] = 3; // declares three entries, but only two table words remain
        words[24] = 0x000B; // first valid entry would target this case
        words[25] = 0x0009; // delay slot
        words[32] = 0x000B; // second valid entry would target this case
        words[33] = 0x0009; // delay slot
        words[40] = 0x000B; // out-of-range path RTS
        words[41] = 0x0009; // delay slot
        words[42] = 0x001A; // first available table word -> BASE+0x30
        words[43] = 0x002A; // second available table word -> BASE+0x40

        let function = build_function(&image(&words), BASE, BASE, 64);
        assert!(
            !function.blocks.iter().any(|block| block.addr == BASE + 0x30),
            "a truncated table must not enqueue even its valid first entry"
        );
        assert!(
            !function.blocks.iter().any(|block| block.addr == BASE + 0x40),
            "a truncated table must not enqueue its available prefix"
        );
    }

    #[test]
    fn aot_discovery_translates_call_continuations_after_delay_slots() {
        for call in [0xB002, 0x420B] {
            let data = image(&[call, 0x0009, 0x000B, 0x0009, 0x000B, 0x0009]);
            let functions = discover(&data, BASE, BASE, 10);
            let block_addresses: Vec<_> =
                functions[0].blocks.iter().map(|block| block.addr).collect();
            assert_eq!(block_addresses, [BASE, BASE + 4], "call {call:#06x}");
        }
    }

    #[test]
    fn aot_discovery_reads_little_endian_target_from_call_literal_slot() {
        let data = image(&[
            0xD202, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0010, 0x8C01, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|f| f.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x10]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 0x10]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_mova_r0_setup() {
        // Same caller pattern as Sega GT at 0x8C14A5F6: R3 holds the literal
        // target, while MOVA changes only R0 before JSR @R3.
        let base = 0x8C14_A5F6u32;
        let target = 0x8C18_26FAu32;
        let literal = 0x8C14_A6A4u32;
        let mut data = vec![0; (target - base) as usize + 2];
        for (addr, raw) in [(base, 0xD32B_u16), (base + 2, 0xC729), (base + 4, 0x430B), (base + 6, 0xF408), (target, 0x4F22)] {
            let offset = (addr - base) as usize;
            data[offset..offset + 2].copy_from_slice(&raw.to_le_bytes());
        }
        let offset = (literal - base) as usize;
        data[offset..offset + 4].copy_from_slice(&target.to_le_bytes());
        let entries: Vec<_> = discover(&data, base, base, 8)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [base, target]);

        // The same MOVA does clobber a pending literal target when JSR uses R0.
        let mut clobbered = data;
        clobbered[0..2].copy_from_slice(&0xD02B_u16.to_le_bytes());
        clobbered[4..6].copy_from_slice(&0x400B_u16.to_le_bytes());
        let entries: Vec<_> = discover(&clobbered, base, base, 8)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [base]);
    }

    #[test]
    fn aot_discovery_follows_literal_loaded_jump_past_other_register_load() {
        let data = image(&[
            0x0009, 0xD202, 0xD303, 0x422B, 0x0009, 0x0000, 0x0010, 0x8C01, 0x000B, 0x0009, 0x0000,
            0x0000,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|f| f.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x10]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_add_immediate() {
        // Mirrors the Sega GT callsite: MOV.L loads R2, ADD #16,R3, then
        // JSR @R2. The arithmetic must not invalidate R2's literal target.
        let data = image(&[
            0xD203, 0x7310, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x20]);

        let clobbered = image(&[
            0xD203, 0x7210, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }

    #[test]
    fn aot_discovery_keeps_call_target_across_and_imm_on_r0() {
        // The PAL caller loads its JSR target into R3, then updates R0 with
        // MOV.L/ADD/AND before JSR @R3. AND #imm only writes R0.
        let target = BASE + 0x40;
        let mut words = vec![0x0009; 34];
        words[0] = 0xD307; // MOV.L @(disp,PC),R3; literal at BASE+0x20
        words[1] = 0x60E2; // MOV.L @R14,R0
        words[2] = 0x7001; // ADD #1,R0
        words[3] = 0xC901; // AND #1,R0
        words[4] = 0x22D2; // MOV.L R2,@R13
        words[5] = 0x430B; // JSR @R3
        words[6] = 0x6403; // delay slot: MOV R0,R4
        words[7] = 0x000B; // continuation: RTS
        words[8] = 0x0009;
        words[16] = target as u16;
        words[17] = (target >> 16) as u16;
        words[32] = 0x000B; // target entry: RTS
        words[33] = 0x0009;

        let data = image(&words);
        let functions = discover_from(&data, BASE, &[BASE], 10);
        let entries: Vec<_> = functions.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [BASE, target]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_register_add() {
        // Sega GT loads the JSR target into R3, then adjusts other registers
        // before the call (including ADD R12,R2 at 0x8C16B372).
        let make_image = |arithmetic| {
            let mut words = vec![
                0xD307, // MOV.L @(disp,PC),R3; literal slot at BASE + 0x20
                arithmetic, // ADD to R2 in the real sequence; R3 must survive
                0x34CC, // ADD R12,R4; unrelated to the pending R3 target
                0x430B, // JSR @R3
                0x34CC, // delay slot
                0x000B, 0x0009, // continuation
            ];
            words.resize(16, 0x0000); // align/fill before literal slot
            words.extend([0x0030, 0x8C01]); // target 0x8C010030
            words.resize(24, 0x0009);
            words.extend([0x4F22, 0x0009]); // valid code at target
            image(&words)
        };
        let data = make_image(0x32CC);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);

        // Arithmetic that writes the actual jump register must invalidate it.
        let clobbered = make_image(0x33CC);
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }
    #[test]
    fn aot_discovery_keeps_literal_target_across_an_immediate_compare() {
        // Sega GT at 0x8C16B56C loads a callback into R11, compares R8 with an
        // immediate and branches; the comparison must not drop the pending
        // target, or JSR @R11 at 0x8C16B596 stays untranslated.
        const CALLER: u32 = 0x8C16_B560;
        const TARGET: u32 = 0x8C16_B64C;

        let mut words = vec![0x0009u16; 10];
        words[0] = 0xDB3E; // MOV.L @(disp,PC),R11 -> literal slot at CALLER + 0xFC
        words[2] = 0x8801; // CMP/EQ #1,R8
        words[3] = 0x8902; // BT to the JSR block at CALLER + 0x0E
        words[4] = 0xE700; // delay slot: MOV #0,R7
        words[5] = 0x000B; // fallthrough path: RTS
        words[7] = 0x4B0B; // JSR @R11
        words[9] = 0x000B; // RTS
        words.resize(0x76, 0x0009);
        words.extend([0x000B, 0x0009]); // valid code at the target
        words.resize(0x7E, 0x0009);
        words.extend([0xB64C, 0x8C16]); // literal target
        words.resize(0x82, 0x0009);

        let entries: Vec<_> = discover(&image(&words), CALLER, CALLER, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert!(entries.contains(&TARGET), "{entries:?}");
    }

    #[test]
    fn aot_discovery_keeps_callee_saved_literal_target_across_a_call() {
        // Sega GT at 0x8C16B56C loads a callback into R11, calls another
        // function, then uses JSR @R11. R11 is callee-saved in the SH-4 ABI,
        // so the target survives the call; a caller-saved register does not.
        const CALLER: u32 = 0x8C19_4200;
        const TARGET: u32 = 0x8C19_42EC;

        fn caller_image(load: u16, call: u16) -> Vec<u8> {
            let mut words = vec![0x0009u16; 8];
            words[0] = load; // MOV.L @(disp,PC),Rn -> literal slot at CALLER + 0xFC
            words[2] = 0x4C0B; // JSR @R12; the callee may clobber R0-R7 only
            words[4] = call; // JSR @Rn
            words[6] = 0x000B; // RTS
            words.resize(0x76, 0x0009);
            words.extend([0x000B, 0x0009]); // valid code at the target
            words.resize(0x7E, 0x0009);
            words.extend([0x42EC, 0x8C19]); // literal target
            words.resize(0x82, 0x0009);
            image(&words)
        }

        let entries: Vec<_> = discover(&caller_image(0xDB3E, 0x4B0B), CALLER, CALLER, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert!(entries.contains(&TARGET), "{entries:?}");

        // R0 is caller-saved: the same shape must not keep the target.
        let entries: Vec<_> = discover(&caller_image(0xD03E, 0x400B), CALLER, CALLER, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert!(!entries.contains(&TARGET), "{entries:?}");
    }

    #[test]
    fn aot_discovery_carries_literal_target_across_branch_loop_to_indirect_call() {
        let make_image = |middle| {
            let mut words = vec![
                0x430B, // Earlier JSR whose continuation begins the literal-load block
                0x0009, // delay slot
                0xDB3E, // MOV.L @(disp,PC),R11; literal slot at BASE + 0x100
                0x6A43, // MOV R4,R10
                0x7A10, // ADD #16,R10
                0x6543, // MOV R4,R5
                0x6C43, // MOV R4,R12
                0x6D43, // MOV R4,R13
                0x9236, // MOV.W @(disp,PC),R2
                0x60E2, // MOV.L @R14,R0
                0x63D2, // MOV.L @R13,R3
                0x320C, // ADD R0,R2
                0x323C, // ADD R3,R2
                0x6120, // MOV.B @R2,R1
                middle, // NOP normally; clobber R11 before either branch path
                0x2118, // TST R1,R1
                0x8905, // BT to the JSR block at BASE + 0x2C
                0x0009,
                0xAFFC, // BRA back to the BT block, forming a loop
                0x0009, // delay slot
                0x0009, 0x0009, 0x0009,
                0x4B0B, // JSR @R11
                0x0009, // delay slot
                0x000B, 0x0009, // continuation returns before the literal pool
            ];
            words.resize(128, 0x0009);
            words.extend([0x0180, 0x8C01]); // target 0x8C010180
            words.resize(192, 0x0009);
            words.extend([0x000B, 0x0009]); // valid code at target
            image(&words)
        };

        let data = make_image(0x0009);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x180]);

        // A definition on the loop path invalidates the target at the join.
        let clobbered = make_image(0xEB01); // MOV #1,R11
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }

    #[test]
    fn aot_discovery_tracks_pal_literal_through_real_loop_blocks_and_call_continuation() {
        // PAL caller at 0x8C194690: the initial JSR returns at 0x8C194696,
        // where R11 is loaded from 0x8C194734. The BT/BF.S loop then reaches
        // JSR @R11 at 0x8C1946B4. A separate path that overwrites R11 must
        // invalidate the cross-block target.
        let base = 0x8C19_4680u32;
        let entry = base + 0x10;
        let call_target = 0x8C19_5E1Cu32;
        let literal = base + 0xB4;
        let mut words = vec![0x0009; ((call_target - base) / 2 + 2) as usize];
        let put = |words: &mut [u16], addr: u32, raw: u16| {
            words[((addr - base) / 2) as usize] = raw;
        };
        for (addr, raw) in [
            (entry, 0xE300),        // MOV #0,R3
            (entry + 2, 0x400B),    // JSR @R0; continuation 0x8C194696
            (entry + 4, 0x0009),    // delay slot
            (base + 0x16, 0xE400),  // harmless setup at 0x8C194696
            (base + 0x18, 0xDB26),  // MOV.L @(PC),R11 -> 0x8C194734
            (base + 0x1A, 0x6A43),  // MOV R4,R10
            (base + 0x1C, 0x7A10),  // ADD #16,R10
            (base + 0x1E, 0x6543),  // MOV R4,R5
            (base + 0x20, 0x6C43),  // MOV R4,R12
            (base + 0x22, 0x6D43),  // MOV R4,R13
            (base + 0x24, 0x9236),  // MOV.W @(PC),R2
            (base + 0x26, 0x60E2),  // MOV.L @R14,R0
            (base + 0x28, 0x63D2),  // MOV.L @R13,R3
            (base + 0x2A, 0x320C),  // ADD R0,R2
            (base + 0x2C, 0x323C),  // ADD R3,R2
            (base + 0x2E, 0x6120),  // MOV.B @R2,R1
            (base + 0x30, 0x2118),  // TST R1,R1
            (base + 0x32, 0x8901),  // BT 0x8C1946B8
            (base + 0x34, 0x4B0B),  // JSR @R11 at 0x8C1946B4
            (base + 0x36, 0x64C2),  // delay slot
            (base + 0x38, 0x7D04),  // loop body
            (base + 0x3A, 0x3DA2),
            (base + 0x3C, 0x8FF2),  // BF/S 0x8C1946A4
            (base + 0x3E, 0x7C04),  // delay slot
            (call_target, 0x4F22),  // valid target code
            (call_target + 2, 0x0009),
        ] {
            put(&mut words, addr, raw);
        }
        let slot_index = ((literal - base) / 2) as usize;
        words[slot_index..slot_index + 2]
            .copy_from_slice(&[(call_target & 0xFFFF) as u16, (call_target >> 16) as u16]);
        let data = image(&words);
        let function = build_function(&data, base, entry, 400);
        let facts = block_literal_facts(&data, base, &function);
        let jsr_index = function.blocks.iter().position(|block| block.addr == base + 0x34).unwrap();
        assert!(facts[jsr_index].as_ref().unwrap()[11].contains(&call_target));
        let entries: Vec<_> = discover_from(&data, base, &[entry], 16)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [entry, call_target]);

        // A definition on the only path before JSR must invalidate the target.
        put(&mut words, base + 0x2E, 0xEB01); // MOV #1,R11
        let clobbered = image(&words);
        let entries: Vec<_> = discover_from(&clobbered, base, &[entry], 16)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [entry]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_register_loads_and_move() {
        // The second unrelated setup instruction writes R2, while the call
        // target remains in R1 (the Sega GT callsite shape).
        let data = image(&[
            0xD103, 0xE201, 0xD302, 0x410B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x20]);

        let clobbered = image(&[
            0xD103, 0xE101, 0xD302, 0x410B, 0x0009, 0x000B, 0x0009, 0x0000, 0x0020, 0x8C01, 0x0000,
            0x0000, 0x0000, 0x0000, 0x0000, 0x0000, 0x000B, 0x0009,
        ]);
        let entries: Vec<_> = discover(&clobbered, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_stack_argument_stores() {
        // The target is loaded into R3, then stack arguments are stored
        // before JSR @R3. Those stores do not clobber the call register.
        let mut words = vec![
            0xD304, // MOV.L @(disp,PC),R3; literal slot at BASE + 20
            0x1F51, 0x1F52, 0x1F53, 0x1F54, // MOV.L R5,@(disp,R15)
            0x430B, // JSR @R3
            0x0009, // delay slot
            0x000B, 0x0009, // continuation (RTS, NOP)
            0x0000, // align/fill before literal slot
            0x0030, 0x8C01, // target 0x8C010030
        ];
        words.resize(24, 0x0009);
        words.extend([0x000B, 0x0009]);
        let data = image(&words);
        let entries: Vec<_> = discover(&data, BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_register_moves() {
        // Mirrors the target callsite: literal target in R3, two unrelated
        // register moves and an immediate setup, then JSR @R3.
        let make_image = |move_word| {
            let mut words = vec![
                0xD304, // MOV.L @(disp,PC),R3; literal slot at BASE + 20
                move_word, 0x6783, // MOV R8,R7
                0xE601, // MOV #1,R6
                0x430B, // JSR @R3
                0x54F1, // delay slot
                0x000B, 0x0009, // continuation
                0x0000, 0x0000, // align/fill before literal slot
                0x0030, 0x8C01, // target 0x8C010030
            ];
            words.resize(24, 0x0009);
            words.extend([0x000B, 0x0009]);
            image(&words)
        };

        let entries: Vec<_> = discover(&make_image(0x65D3), BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);

        // MOV R4,R3 clobbers the loaded target and must prevent discovery.
        let clobbered: Vec<_> = discover(&make_image(0x6343), BASE, BASE, 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(clobbered, [BASE]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_unrelated_displacement_load() {
        // Mirrors the Sega GT callsite: R3 holds the literal target, while
        // MOV.L @(12,R15),R7 loads an unrelated stack argument before JSR.
        let make_image = |load_word| {
            let mut words = vec![
                0xD304, // MOV.L @(disp,PC),R3; literal slot at BASE + 20
                0x2F26, // MOV.L R2,@-R15
                load_word, 0x430B, // JSR @R3
                0x54F4, // delay slot
                0x000B, // continuation
                0x0009, 0x0000, 0x0000, 0x0000, // align/fill
                0x0030, 0x8C01, // target 0x8C010030
            ];
            words.resize(24, 0x0009);
            words.extend([0x000B, 0x0009]);
            image(&words)
        };

        let functions = discover_from(&make_image(0x57F3), BASE, &[BASE], 2);
        let entries: Vec<_> = functions.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [BASE, BASE + 0x30]);
        let call_block = functions[0]
            .blocks
            .iter()
            .find(|block| matches!(&block.end, super::End::CallReg { reg: 3, .. }))
            .expect("caller instructions should be in one JSR block");
        assert!(call_block
            .insns
            .iter()
            .any(|insn| insn.op == super::Op::MovLLoadPc && insn.n == 3));
        assert!(call_block
            .insns
            .iter()
            .any(|insn| insn.op == super::Op::MovLStoreDec && insn.n == 15));
        assert!(call_block
            .insns
            .iter()
            .any(|insn| insn.op == super::Op::MovLLoadDisp && insn.n == 7));

        // The target ranks second from this caller: a one-function cap excludes it,
        // while a cap of two includes it. The real PAL run had 1511 functions under
        // its configured cap of 3000, so that run was not capped.
        let capped: Vec<_> = discover_from(&make_image(0x57F3), BASE, &[BASE], 1)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(capped, [BASE]);

        // The same load into R3 overwrites the literal target and must stop discovery.
        let clobbered: Vec<_> = discover_from(&make_image(0x53F3), BASE, &[BASE], 10)
            .into_iter()
            .map(|function| function.entry)
            .collect();
        assert_eq!(clobbered, [BASE]);
    }

    #[test]
    fn aot_discovery_follows_literal_call_past_fpu_register_ops() {
        // Same-dump Sega GT shape: D234 loads R2; FMOV register-only/FPU
        // operations preserve R2; JSR @R2 follows. The delayed store is not
        // part of the preceding instruction list used for target resolution.
        let base = 0x8C14_A5AC;
        let target: u32 = 0x8C17_5A78;
        let make_image = |middle: u16| {
            let mut data = vec![0u8; (target - base + 2) as usize];
            for (index, word) in [0xD234, 0xF43A, middle, 0x420B, 0xF427].iter().enumerate() {
                data[index * 2..index * 2 + 2].copy_from_slice(&word.to_le_bytes());
            }
            // D234's literal slot is ((PC + 4) & ~3) + 0x34*4 = base+0xD4.
            data[0xD4..0xD8].copy_from_slice(&target.to_le_bytes());
            let target_off = (target - base) as usize;
            data[target_off..target_off + 2].copy_from_slice(&0xD418u16.to_le_bytes());
            data
        };

        let data = make_image(0xF266);
        let caller = build_function(&data, base, base, 10);
        let call_block = caller.blocks.iter().find(|block| {
            matches!(&block.end, End::CallReg { reg: 2, .. })
        }).expect("fixture should decode as JSR @R2");
        assert_eq!(call_block.insns.iter().map(|insn| insn.raw).collect::<Vec<_>>(), [0xD234, 0xF43A, 0xF266]);
        assert_eq!(call_block.insns[0].d as u32, base + 0xD4);
        assert_eq!(block_literal_target(&data, base, call_block, 2), Some(target));
        let functions = discover_from(&data, base, &[base], 10);
        let entries: Vec<_> = functions.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [base, target]);

        let clobbered = discover_from(&make_image(0xE200), base, &[base], 10);
        let entries: Vec<_> = clobbered.iter().map(|function| function.entry).collect();
        assert_eq!(entries, [base]);
    }

    #[test]
    fn aot_discovery_prioritizes_reachable_code_over_pending_seeds() {
        let data = image(&[
            0x0009, 0xD202, 0xD303, 0x422B, 0x0009, 0x0000, 0x0010, 0x8C01, 0x000B, 0x0009, 0x000B,
            0x0009,
        ]);
        for seeds in [
            vec![BASE, BASE + 0x14],
            vec![BASE, BASE + 0x14, BASE + 0x10],
        ] {
            let entries: Vec<_> = discover_from(&data, BASE, &seeds, 2)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE, BASE + 0x10]);
            let entries: Vec<_> = discover_from(&data, BASE, &seeds, 4)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE, BASE + 0x10, BASE + 0x14]);
        }
        let direct = image(&[0xB002, 0x0009, 0x000B, 0x0009, 0x000B, 0x0009]);
        let entries: Vec<_> = discover_from(&direct, BASE, &[BASE, BASE + 4], 2)
            .into_iter()
            .map(|f| f.entry)
            .collect();
        assert_eq!(entries, [BASE, BASE + 8]);
    }

    #[test]
    fn aot_discovery_does_not_follow_a_clobbered_literal_target() {
        for transfer in [0x420B, 0x422B] {
            let data = image(&[
                0xD202, 0x6233, transfer, 0x0009, 0x000B, 0x0009, 0x0010, 0x8C01, 0x000B, 0x0009,
            ]);
            let entries: Vec<_> = discover(&data, BASE, BASE, 10)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE], "transfer {transfer:#06x}");
        }
    }

    #[test]
    fn aot_discovery_rejects_truncated_literals_and_invalid_targets() {
        for literal in [&[0x0010][..], &[0x0001, 0x8C01], &[0x0200, 0x8C01]] {
            let mut data = image(&[0xD202, 0x420B, 0x0009, 0x000B, 0x0009, 0x0000]);
            data.extend(image(literal));
            let entries: Vec<_> = discover(&data, BASE, BASE, 10)
                .into_iter()
                .map(|f| f.entry)
                .collect();
            assert_eq!(entries, [BASE], "literal words: {literal:?}");
            assert!(scan_seeds(&data, BASE, 10).is_empty());
        }
    }

    #[test]
    fn braf_discovery_handles_mov_imm_bound_like_sega_gt_mode_switch() {
        // Exact Sega GT 0x8c054e00 pattern: MOV #2,R1; CMP/HS R1,R0; BF +2; BRA default; NOP;
        // SHLL R0; MOV R0,R1; MOVA table,R0; MOV.W @(R0,R1),R0; BRAF R0; NOP
        let mut words = vec![0x0009; 0x2C];
        words[0] = 0xE102; // MOV #2, R1 (MovImm)
        words[1] = 0x3012; // CMP/HS R1, R0
        words[2] = 0x8B01; // BF BASE+0x0A
        words[3] = 0xA023; // BRA BASE+0x50
        words[4] = 0x0009; // NOP
        words[5] = 0x4000; // SHLL R0
        words[6] = 0x6103; // MOV R0, R1
        words[7] = 0xC704; // MOVA BASE+0x20, R0
        words[8] = 0x001D; // MOV.W @(R0,R1), R0
        words[9] = 0x0023; // BRAF R0 (base = BASE+0x16)
        words[10] = 0x0009; // NOP
        words[16] = 0x001A; // case 0 -> BASE+0x30
        words[17] = 0x002A; // case 1 -> BASE+0x40
        words[24] = 0x000B; // RTS at BASE+0x30
        words[32] = 0x000B; // RTS at BASE+0x40
        words[40] = 0x000B; // RTS at BASE+0x50
        let function = build_function(&image(&words), BASE, BASE, 64);
        assert!(function.blocks.iter().any(|b| b.addr == BASE + 0x30));
        assert!(function.blocks.iter().any(|b| b.addr == BASE + 0x40));
    }

    #[test]
    fn scan_seeds_discovers_stsl_pr_and_callee_push_prologues() {
        // 0x8c070804 (4-byte aligned) + 0x8c0ad866 (2-byte aligned) patterns:
        // sts.l pr, @-r15 (0x4F22); add #-8, r15 (0x7FF8)
        // plus mov.l r8, @-r15 (0x2F86); sts.l pr, @-r15 (0x4F22)
        let data = image(&[
            0x000B, 0x0009, // rts; nop at BASE
            0x4F22, 0x7FF8, // sts.l pr, @-r15; add #-8, r15 at BASE+4 (4-byte aligned)
            0x000B, 0x0009, // rts; nop at BASE+8
            0x0009,         // pad 2 bytes so next prologue is at BASE+14 (2-byte aligned, % 4 == 2)
            0x4F22, 0x7FF8, // sts.l pr, @-r15; add #-8, r15 at BASE+14
            0x000B, 0x0009, // rts; nop at BASE+18
            0x2F86, 0x4F22, // mov.l r8, @-r15; sts.l pr, @-r15 at BASE+22 (2-byte aligned)
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4, BASE + 14, BASE + 22]);
    }

    #[test]
    fn scan_seeds_discovers_leaf_sp_alloc_prologues_like_sega_gt_0x8c0a89ba() {
        let data = image(&[
            0x000B, 0x0009, // rts; nop at BASE
            0x7FF8, 0x63F3, // add #-8,r15; mov r15,r3 at BASE+4 (after rts)
            0x7F08, 0x000B, 0x0009, // add #8,r15; rts; nop
            0x7FF8, 0x63F3, // BASE+14 (after rts, 2-byte aligned)
            0x000B, 0x0009, // rts; nop
            0x8F62, 0x8C05, // literal pool word 0x8c058f62 at BASE+22
            0x7FF8, 0x63F3, // BASE+26: 2-byte aligned after literal (mid-pool) -> rejected
            0x0009,
            0x8F62, 0x8C05, // literal at BASE+32
            0x7FF8, 0x63F3, // BASE+36 (4-byte aligned after literal)
            0x7FF8, 0x6233, // add #-8,r15 mid-function without mov from r15 -> rejected
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4, BASE + 14, BASE + 36]);
    }

    #[test]
    fn scan_seeds_discovers_sts_pr_followed_by_mova() {
        let data = image(&[
            0x000B, 0x0009, // rts; nop
            0x4F22, 0xC723, // sts.l pr,@-r15; mova @(disp,pc),r0 (like 0x8c02318c)
            0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4]);
    }

    #[test]
    fn scan_seeds_discovers_leaf_sp_store_like_0x8c09978c() {
        let data = image(&[
            0x978C, 0x8C09, // literal pool word 0x8c09978c
            0x7FFC, 0x2F42, // add #-4,r15; mov.l r4,@r15
            0x7F04, 0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4]);
    }

    #[test]
    fn scan_seeds_discovers_leaf_sp_disp_store_like_0x8c09b970() {
        let data = image(&[
            0xFB92, 0x8C0B, // literal pool word 0x8c0bfb92
            0x7FF8, 0x1F41, // add #-8,r15; mov.l r4,@(4,r15)
            0x2F52, 0x7F08, 0x000B, 0x0009,
            0x7FF8, 0x1F41, // immediately after rts; nop (like 0x8c09b97c)
            0x2F52, 0x7F08, 0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 4, BASE + 16]);
    }

    #[test]
    fn scan_seeds_discovers_tiny_leaf_after_rts_like_0x8c196292() {
        let data = image(&[
            0x345C, 0x000B, 0x2461, // add r5,r4; rts; mov.w r6,@r4 (0x8c19628c)
            0x345C, 0x000B, 0x2461, // add r5,r4; rts; mov.w r6,@r4 (0x8c196292)
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE + 6]);
    }

    #[test]
    fn scan_seeds_discovers_large_sp_alloc_prologue_like_0x8c0a9344() {
        let data = image(&[
            0x4F22, 0x906F, 0x3F0C, // sts.l pr,@-r15; mov.w @(disp,pc),r0; add r0,r15
            0x000B, 0x0009,
        ]);
        assert_eq!(scan_seeds(&data, BASE, 10), [BASE]);
    }

    #[test]
    fn scan_seeds_discovers_scheduled_callee_push_after_rts_like_0x8c151256() {
        let data = image(&[
            0x000B, 0x6EF6, // rts; mov.l @r15+,r14
            0x2FE6, 0xE004, 0x2FD6, 0x2FC6, // mov.l r14,@-r15; mov #4,r0; mov.l r13,@-r15; mov.l r12,@-r15
            0x000B, 0x0009,
        ]);
        let seeds = scan_seeds(&data, BASE, 10);
        assert!(seeds.contains(&(BASE + 4)), "expected BASE+4 in {seeds:?}");
    }

    #[test]
    fn scan_seeds_discovers_scheduled_callee_push_without_rts_like_0x8c1bd360() {
        let data = image(&[
            0x0009, 0x0009,
            0x2FE6, 0x6E43, 0x2FD6, 0x4F22, // mov.l r14,@-r15; mov r4,r14; mov.l r13,@-r15; sts.l pr,@-r15
            0x000B, 0x0009,
        ]);
        let seeds = scan_seeds(&data, BASE, 10);
        assert!(seeds.contains(&(BASE + 4)), "expected BASE+4 in {seeds:?}");
    }
}
