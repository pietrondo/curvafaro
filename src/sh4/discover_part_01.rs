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

