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
    Branch { target: u32, cond: Option<bool>, fallthrough: u32, delay: Option<Insn> },
    /// Chiamata a funzione con indirizzo noto (bsr).
    Call { target: u32, ret: u32, delay: Option<Insn> },
    /// Chiamata indiretta (jsr @rN).
    CallReg { reg: u8, ret: u32, delay: Option<Insn> },
    /// Ritorno: rts torna a PR, rte ripristina SR e torna a SPC.
    Return { delay: Option<Insn>, from_exception: bool },
    /// Salto indiretto (jmp @rN).
    Indirect { reg: u8, delay: Option<Insn> },
    /// Controllo non tradotto (braf, bsrf, trapa): riparte l'interprete da lì.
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
    let off = addr.wrapping_sub(base) as usize;
    if off + 1 < image.len() {
        Some(u16::from_le_bytes([image[off], image[off + 1]]))
    } else {
        None
    }
}

fn nop() -> Insn {
    Insn { op: Op::Nop, n: 0, m: 0, d: 0, raw: 0x0009 }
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
                Some(word_at(image, d, base).map(|w| decode(w, d)).unwrap_or_else(nop))
            } else {
                None
            };
            let ret = if delayed { addr + 4 } else { addr + 2 };
            break match insn.op {
                Op::Bra => {
                    queue.push_back(insn.d as u32);
                    End::Branch { target: insn.d as u32, cond: None, fallthrough: ret, delay }
                }
                Op::Bt | Op::BtS => {
                    queue.push_back(insn.d as u32);
                    queue.push_back(ret);
                    End::Branch { target: insn.d as u32, cond: Some(true), fallthrough: ret, delay }
                }
                Op::Bf | Op::BfS => {
                    queue.push_back(insn.d as u32);
                    queue.push_back(ret);
                    End::Branch { target: insn.d as u32, cond: Some(false), fallthrough: ret, delay }
                }
                Op::Bsr => End::Call { target: insn.d as u32, ret, delay },
                Op::Jsr => End::CallReg { reg: insn.n, ret, delay },
                Op::Jmp => End::Indirect { reg: insn.n, delay },
                Op::Rts => End::Return { delay, from_exception: false },
                Op::Rte => End::Return { delay, from_exception: true },
                _ => End::Fallback { addr },
            };
        };
        blocks.push(Block { addr: start, insns, end });
    }
    Function { entry, blocks }
}

/// Scopre le funzioni a partire da un elenco di ingressi: segue le chiamate
/// dirette e quelle indirette il cui bersaglio è caricato da un letterale.
pub fn discover_from(image: &[u8], base: u32, seeds: &[u32], max_functions: usize) -> Vec<Function> {
    let mut entries: BTreeSet<u32> = BTreeSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    for s in seeds {
        if base <= *s && (*s as usize) < base as usize + image.len() && entries.insert(*s) {
            queue.push_back(*s);
        }
    }
    let mut functions = Vec::new();

    while let Some(start) = queue.pop_front() {
        if functions.len() >= max_functions {
            break;
        }
        let f = build_function(image, base, start, 400);
        for b in &f.blocks {
            if let End::Call { target, .. } = b.end {
                if entries.insert(target) {
                    queue.push_back(target);
                }
            }
            if let End::CallReg { reg, .. } = b.end {
                for insn in &b.insns {
                    if insn.op == Op::MovLLoadPc && insn.n == reg {
                        let target = insn.d as u32;
                        if base <= target
                            && target < base + image.len() as u32
                            && entries.insert(target)
                        {
                            queue.push_back(target);
                        }
                    }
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
/// (`mov.l @(disp,PC),rN` + `jsr @rN`) e il prologo tipico SH-4
/// (`mov.l r14,@-r15` + `sts.l pr,@-r15`). E' una scoperta statica, quindi
/// possono comparire candidati falsi: restano codice mai chiamato.
pub fn scan_seeds(image: &[u8], base: u32, limit: usize) -> Vec<u32> {
    let mut seeds: BTreeSet<u32> = BTreeSet::new();
    let in_range = |a: u32| {
        a >= base && ((a - base) as usize) + 1 < image.len() && a & 1 == 0
    };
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

        if insn.op == Op::Bsr && in_range(insn.d as u32) {
            seeds.insert(insn.d as u32);
        }
        if off % 4 == 0 && w == 0x2FE6 {
            if word(off + 2) == Some(0x4F22) {
                seeds.insert(addr);
            }
        }
        if insn.op == Op::MovLLoadPc && in_range(insn.d as u32) {
            if let Some(next) = word(off + 2) {
                let call = decode(next, addr.wrapping_add(2));
                if call.op == Op::Jsr && call.n == insn.n {
                    seeds.insert(insn.d as u32);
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
