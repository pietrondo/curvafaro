#[cfg(windows)]
#[path = "canvas.rs"]
mod canvas;
#[cfg(not(windows))]
#[path = "canvas_sw.rs"]
mod canvas;

#[cfg(not(feature = "split-gen"))]
mod dc;
#[cfg(not(feature = "split-gen"))]
mod disc;
#[cfg(not(feature = "split-gen"))]
mod sh4;
#[cfg(not(feature = "split-gen"))]
mod sha256;

#[cfg(feature = "split-gen")]
pub(crate) use segagt_core::{dc, disc, sh4, sha256};

mod audio;
mod drive;
mod font;
mod game;
mod boot;
mod gen;
mod gpu;
mod launcher;
mod mechanics;
mod png;
mod settings;
mod verify;
mod view;

#[cfg(windows)]
mod win;
#[cfg(not(windows))]
mod win_stub;

#[cfg(windows)]
use win as platform;
#[cfg(not(windows))]
use win_stub as platform;

use std::time::{Duration, Instant};

const WIDTH: i32 = 1280;
const HEIGHT: i32 = 720;
const DISC_NAME: &str = "Sega GT.nrg";

/// Trova la copia del gioco: variabile `SEGAGT_DISC`, poi la cartella corrente,
/// poi la cartella personale. Nessun percorso assoluto del PC di sviluppo.
fn default_disc() -> String {
    if let Ok(p) = std::env::var("SEGAGT_DISC") {
        if !p.is_empty() {
            return p;
        }
    }
    let mut candidates: Vec<String> = vec![
        DISC_NAME.to_string(),
        "sega gt.nrg".to_string(),
        "sega-gt.nrg".to_string(),
    ];
    // La copia dell'utente nella cartella del progetto (accanto a app/).
    if let Ok(cwd) = std::env::current_dir() {
        for up in [".", "..", "../.."] {
            candidates.push(format!("{up}/Sega GT.nrg"));
            candidates.push(format!("{up}/segagt/Sega GT.nrg"));
        }
    }
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(var) {
            for name in [DISC_NAME, "Downloads/Sega GT.nrg"] {
                candidates.push(format!("{home}/{name}"));
            }
        }
    }
    for c in &candidates {
        if std::path::Path::new(c).is_file() {
            return c.clone();
        }
    }
    DISC_NAME.to_string()
}

/// Cartella dei dati del gioco: il launcher passa `RECOMPLAUNCHER_DATA`;
/// `SEGAGT_DATA` fa lo stesso per chi lo lancia a mano. Mai accanto al programma.
fn data_dir() -> std::path::PathBuf {
    for key in ["RECOMPLAUNCHER_DATA", "SEGAGT_DATA"] {
        if let Ok(p) = std::env::var(key) {
            if !p.is_empty() {
                return std::path::PathBuf::from(p);
            }
        }
    }
    std::path::PathBuf::from("recompdata")
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    args.iter().find_map(|arg| arg.strip_prefix(&prefix).map(str::to_owned))
        .or_else(|| args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone()))
}

fn arg_values(args: &[String], name: &str) -> Vec<String> {
    let prefix = format!("{name}=");
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if let Some(val) = args[i].strip_prefix(&prefix) {
            out.push(val.to_owned());
        } else if args[i] == name && i + 1 < args.len() {
            out.push(args[i + 1].clone());
            i += 1;
        }
        i += 1;
    }
    out
}

fn self_test_failure_json(detail: &str) -> String {
    let detail = detail.replace('\\', "\\\\").replace('"', "'").replace('\n', " ");
    format!(
        "{{\"version\":1,\"steps\":[{{\"step\":\"move\",\"passed\":false,\"detail\":\"{detail}\"}},{{\"step\":\"act\",\"passed\":false,\"detail\":\"{detail}\"}},{{\"step\":\"hud\",\"passed\":false,\"detail\":\"{detail}\"}},{{\"step\":\"boot\",\"passed\":false,\"detail\":\"{detail}\"}}]}}\n"
    )
}

fn write_self_test_failure(path: &str, detail: &str) {
    let _ = std::fs::write(path, self_test_failure_json(detail));
}

#[cfg(test)]
mod self_test_failure_tests {
    use super::self_test_failure_json;

    #[test]
    fn failure_result_keeps_each_core_step_and_boot() {
        let body = self_test_failure_json("disc load failed");
        for step in ["move", "act", "hud", "boot"] {
            assert!(body.contains(&format!("\"step\":\"{step}\"")));
        }
        assert_eq!(body.matches("\"passed\":false").count(), 4);
    }
}

/// Elenca il disco e controlla di saper estrarre il programma del gioco.
fn probe_disc(path: &str) {
    let mut d = match disc::Disc::open(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("disco non aperto: {e}");
            return;
        }
    };
    let entries = match d.list() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("filesystem non letto: {e}");
            return;
        }
    };
    let files: Vec<_> = entries.iter().filter(|e| !e.is_dir).collect();
    println!("{} cartelle, {} file", entries.len() - files.len(), files.len());
    for e in &files {
        println!("  {:>10}  {}", e.size, e.path);
    }
    if let Some(main) = d.find(&entries, "1ST_READ.BIN") {
        match d.read_at(main.lba, main.size as usize) {
            Ok(data) => println!(
                "1ST_READ.BIN: {} byte, sha256 {}",
                data.len(),
                sha256::sha256(&data)
            ),
            Err(e) => eprintln!("estrazione fallita: {e}"),
        }
    }
}

fn load_program(disc_path: &str) -> Option<Vec<u8>> {
    let mut d = disc::Disc::open(disc_path).ok()?;
    let entries = d.list().ok()?;
    let main = d.find(&entries, "1ST_READ.BIN")?;
    d.read_at(main.lba, main.size as usize).ok()
}

/// Controlla il decodificatore sulle istruzioni riconosciute da Ghidra.
fn decode_check_insns(disc_path: &str, tsv: &str) {
    let Some(data) = load_program(disc_path) else {
        eprintln!("programma non caricato");
        return;
    };
    let Ok(text) = std::fs::read_to_string(tsv) else {
        eprintln!("elenco istruzioni non letto");
        return;
    };
    let (mut total, mut unknown) = (0u64, 0u64);
    let mut samples: Vec<(u32, u16, String)> = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let Some(addr) = parts.next().and_then(|a| u32::from_str_radix(a, 16).ok()) else {
            continue;
        };
        let mnem = parts.next().unwrap_or("").to_string();
        if (addr as usize) + 1 >= data.len() {
            continue;
        }
        let word = u16::from_le_bytes([data[addr as usize], data[addr as usize + 1]]);
        total += 1;
        if sh4::decode(word, addr).op == sh4::Op::Unknown {
            unknown += 1;
            if samples.len() < 25 {
                samples.push((addr, word, mnem));
            }
        }
    }
    println!("istruzioni verificate: {total}, non riconosciute: {unknown}");
    for (off, word, mnem) in samples {
        println!("  0x{off:06x}: 0x{word:04x} (Ghidra: {mnem})");
    }
}

/// Stampa le istruzioni a partire da un indirizzo.
fn disasm(disc_path: &str, start: u32, count: u32) {
    let Some(data) = load_program(disc_path) else {
        eprintln!("programma non caricato");
        return;
    };
    let base = 0x8C01_0000u32;
    let mut addr = start;
    for _ in 0..count {
        let off = addr.wrapping_sub(base) as usize;
        if off + 1 >= data.len() {
            println!("0x{addr:08x}: fuori dal programma");
            break;
        }
        let word = u16::from_le_bytes([data[off], data[off + 1]]);
        let i = sh4::decode(word, addr);
        let extra = match i.op {
            sh4::Op::MovLLoadPc | sh4::Op::MovA => {
                let lit = (i.d as u32).wrapping_sub(base) as usize;
                if lit + 4 <= data.len() {
                    let v = u32::from_le_bytes([data[lit], data[lit + 1], data[lit + 2], data[lit + 3]]);
                    format!("  -> @0x{:08x} = 0x{v:08x}", i.d)
                } else {
                    format!("  -> @0x{:08x}", i.d)
                }
            }
            sh4::Op::MovWLoadPc => format!("  -> @0x{:08x}", i.d),
            sh4::Op::Bra | sh4::Op::Bsr | sh4::Op::Bt | sh4::Op::Bf | sh4::Op::BtS | sh4::Op::BfS => {
                format!("  -> 0x{:08x}", i.d as u32)
            }
            _ => String::new(),
        };
        println!("0x{addr:08x}: {word:04x}  {:?} n={} m={} d={}{extra}", i.op, i.n, i.m, i.d);
        addr = addr.wrapping_add(2);
    }
}

/// Cerca i thunk di chiamata al BIOS e ne ricava numero di funzione e slot.
fn scan_thunks(disc_path: &str) {
    let Some(data) = load_program(disc_path) else {
        eprintln!("programma non caricato");
        return;
    };
    let base = 0x8C01_0000u32;
    let word_at = |off: usize| -> u16 {
        if off + 1 < data.len() {
            u16::from_le_bytes([data[off], data[off + 1]])
        } else {
            0
        }
    };
    let dword_at = |off: usize| -> u32 { word_at(off) as u32 | ((word_at(off + 2) as u32) << 16) };
    let mut ids: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    let mut slots: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    let mut found = 0;
    let mut off = 0usize;
    while off + 6 <= data.len() {
        if word_at(off) == 0x6002 && word_at(off + 2) == 0x402B && word_at(off + 4) == 0x0009 {
            found += 1;
            let mut func_id: Option<u32> = None;
            let mut slot: Option<u32> = None;
            let mut back = off;
            for _ in 0..8 {
                if back < 2 {
                    break;
                }
                back -= 2;
                let w = word_at(back);
                if w & 0xFF00 == 0xD700 && func_id.is_none() {
                    let lit = (((back + 4) & !3) + (w & 0xFF) as usize * 4) as usize;
                    func_id = Some(dword_at(lit));
                } else if w & 0xFF00 == 0xD000 && slot.is_none() {
                    let lit = (((back + 4) & !3) + (w & 0xFF) as usize * 4) as usize;
                    slot = Some(dword_at(lit));
                }
            }
            *ids.entry(func_id.unwrap_or(0xFFFF_FFFF)).or_insert(0) += 1;
            *slots.entry(slot.unwrap_or(0)).or_insert(0) += 1;
        }
        off += 2;
    }
    println!("thunk trovati: {found}");
    println!("numeri di funzione usati:");
    for (id, count) in ids.iter() {
        println!("  r7={id}: {count} thunk");
    }
    println!("slot usati:");
    for (slot, count) in slots.iter() {
        println!("  0x{slot:08x}: {count} thunk");
    }
}

/// Always seed the boot entry and the existing bootstrap root before adding
/// function offsets from Ghidra or candidates from the static scan.
fn function_seeds(tsv: Option<&str>, base: u32, image: &[u8]) -> Vec<u32> {
    const BOOTSTRAP: u32 = 0x8C14_0F60;
    let mut out = vec![base, BOOTSTRAP];
    let required = out.len();
    if let Some(tsv) = tsv {
        if let Ok(text) = std::fs::read_to_string(tsv) {
            for line in text.lines() {
                if let Some(off) =
                    line.split('\t').next().and_then(|a| u32::from_str_radix(a, 16).ok())
                {
                    out.push(base.wrapping_add(off));
                }
            }
        } else {
            eprintln!("elenco funzioni non letto: {tsv}");
        }
    }
    if out.len() == required {
        out.extend(sh4::discover::scan_seeds(image, base, 25000));
    }
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|addr| seen.insert(*addr));
    out
}

const EXTRA_FUNCTIONS: &str = include_str!("../functions.extra");

/// The PAL game copies its exception-vector template from the image into
/// low RAM and relocates the literal at +0x58 to the real handler. The copy
/// lands below the loaded image, so it has no static function entry and must
/// be translated from a synthetic image addressed where the game runs it.
const PAL_VECTOR_TEMPLATE: u32 = 0x8C19_3E38;
const PAL_VECTOR_RUNTIME: u32 = 0x8C00_0600;
const PAL_VECTOR_RELOCATED_LITERAL: u32 = 0x8C19_402C;
const PAL_VECTOR_LITERAL_OFFSET: usize = 0x58;
const PAL_VECTOR_BYTES: usize = 0x60;
/// The user-mode return trampoline at VBR+0 is the same template's RTE/NOP
/// pair. The common handler jumps through R0=VBR when the saved context needs
/// this path, so it must be translated too.
const PAL_RTE_TEMPLATE: u32 = 0x8C19_3E94;
const PAL_RTE_VECTOR: u32 = 0x8C00_0000;
const PAL_RTE_BYTES: usize = 4;
/// FPU-save wrapper reached from the VBlank handler; it uses the register-form
/// FPSCR load that is emitted only for the observed exception-context path.
const PAL_VECTOR_FPU_WRAPPER: u32 = 0x8C1A_7F34;

/// Builds the runtime exception-vector block at 0x8C000600 from the bytes the
/// game copies there. PC-relative operands stay relative to the runtime PC;
/// only the relocated function pointer is written with the observed value.
fn runtime_vector_function(image: &[u8]) -> Option<sh4::discover::Function> {
    let base = 0x8C01_0000u32;
    let start = (PAL_VECTOR_TEMPLATE - base) as usize;
    let mut vector = image.get(start..start + PAL_VECTOR_BYTES)?.to_vec();
    vector[PAL_VECTOR_LITERAL_OFFSET..PAL_VECTOR_LITERAL_OFFSET + 4]
        .copy_from_slice(&PAL_VECTOR_RELOCATED_LITERAL.to_le_bytes());
    Some(sh4::discover::build_function(
        &vector,
        PAL_VECTOR_RUNTIME,
        PAL_VECTOR_RUNTIME,
        400,
    ))
}

/// Translates the RTE/NOP pair at VBR+0 from the same copied template.
fn runtime_rte_vector_function(image: &[u8]) -> Option<sh4::discover::Function> {
    let base = 0x8C01_0000u32;
    let start = (PAL_RTE_TEMPLATE - base) as usize;
    let vector = image.get(start..start + PAL_RTE_BYTES)?.to_vec();
    Some(sh4::discover::build_function(
        &vector,
        PAL_RTE_VECTOR,
        PAL_RTE_VECTOR,
        4,
    ))
}

/// Reads only PAL boot-hash-bound additions for one address-space pass.
fn manifest_seeds(manifest: &str, program_sha256: &str, address_space: &str) -> Vec<u32> {
    let canonical = verify::manifest_code_sha256(program_sha256);
    manifest
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(4, '\t');
            let hash = fields.next()?;
            let space = fields.next()?;
            let address = fields.next()?;
            let _reason = fields.next()?;
            if (hash != program_sha256 && hash != canonical) || space != address_space {
                return None;
            }
            u32::from_str_radix(address.trim_start_matches("0x"), 16).ok()
        })
        .collect()
}

/// Discovers the one verified P2 entry reached by the original boot path.
/// Keep this pass separate: its PC-relative instructions must be emitted at P2.
fn p2_seed_functions(
    image: &[u8],
    max_functions: usize,
    program_sha256: &str,
) -> Vec<sh4::discover::Function> {
    const P2_BASE: u32 = 0xAC01_0000;
    let seeds = manifest_seeds(EXTRA_FUNCTIONS, program_sha256, "P2");
    sh4::discover::discover_from(image, P2_BASE, &seeds, max_functions)
}

