//! Sega GT (Dreamcast) — ricompilazione statica in Rust.
//!
//! Il programma legge il disco dell'utente, carica 1ST_READ.BIN in memoria
//! come farebbe la console ed esegue il codice SH-4 tradotto.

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

#[cfg(test)]
mod function_seed_tests {
    use super::function_seeds;
    use super::manifest_seeds;

    const P2_BASE: u32 = 0xAC01_0000;
    const P2_ENTRY: u32 = 0xAC16_A090;
    const P2_NEXT_ENTRY: u32 = 0xAC16_A86C;

    #[test]
    fn pal_render_callback_starts_after_previous_return_slot() {
        let sha = "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33";
        let base = 0x8c14_9cae;
        let entry = base + 4;
        // Two independent routines: RTS + slot, then a callback with a stack save.
        let image: Vec<u8> = [0x000bu16, 0x0009, 0x2fe6, 0x6ef6, 0x000b, 0x0009]
            .into_iter().flat_map(u16::to_le_bytes).collect();
        let mut seeds = vec![base];
        seeds.extend(manifest_seeds(super::EXTRA_FUNCTIONS, sha, "P1"));
        let functions = crate::sh4::discover::discover_from(&image, base, &seeds, 2);
        assert_eq!(functions.len(), 2);
        assert_eq!(functions[0].entry, base);
        assert_eq!(functions[1].entry, entry);
        assert_eq!(functions[1].blocks[0].addr, entry);
        assert_eq!(functions[1].blocks[0].insns[0].raw, 0x2fe6);
        assert!(!manifest_seeds(super::EXTRA_FUNCTIONS, "other", "P1").contains(&entry));
    }

    #[test]
    fn aot_discovery_keeps_boot_and_bootstrap_before_tsv_seeds() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "segagt-function-seeds-{}-{unique}.tsv",
            std::process::id()
        ));
        std::fs::write(&path, "0\tboot\n20\tfirst\n0\trepeat_boot\n18\tsecond\n20\trepeat_first\n")
            .unwrap();
        let base = 0x8C01_0000;
        let seeds = function_seeds(Some(path.to_str().unwrap()), base, &[0; 0x22]);
        std::fs::remove_file(path).unwrap();
        assert_eq!(seeds, [0x8C01_0000, 0x8C14_0F60, 0x8C01_0020, 0x8C01_0018]);
    }

    #[test]
    fn aot_discovery_starts_at_boot_without_tsv() {
        let seeds = function_seeds(None, 0x8C01_0000, &[0x09, 0x00]);
        assert_eq!(seeds.first(), Some(&0x8C01_0000));
    }

    #[test]
    fn translation_prioritizes_verified_pal_targets_over_low_address_candidates() {
        let base = 0x8c01_0000;
        let sha = "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33";
        let path = std::env::temp_dir().join(format!("pal-priority-{}.tsv", std::process::id()));
        std::fs::write(&path, "20\tlow candidate\n").unwrap();
        let seeds = super::translation_seeds(path.to_str(), base, &[], sha);
        std::fs::remove_file(path).unwrap();
        assert_eq!(seeds[0], base);
        let rank = |pc| seeds.iter().position(|&addr| addr == pc).unwrap();
        assert!(rank(0x8c16_a840) < rank(base + 0x20));
    }

    #[test]
    fn extra_function_manifest_is_bound_to_exact_pal_hash_and_address_space() {
        const PAL: &str = "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33";
        let p1 = manifest_seeds(super::EXTRA_FUNCTIONS, PAL, "P1");
        for entry in [0x8c18_657c, 0x8c18_6582, 0x8c18_664a, 0x8c18_6668, 0x8c19_5e1c, 0x8c16_a840] {
            assert!(p1.contains(&entry), "missing PAL entry {entry:#x}");
        }
        assert!(p1.iter().all(|&pc| (0x8c01_0000..0x8d00_0000).contains(&pc) && pc & 1 == 0));
        let active = super::EXTRA_FUNCTIONS.lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .count();
        assert_eq!(p1.len() + manifest_seeds(super::EXTRA_FUNCTIONS, PAL, "P2").len(), active);
        assert_eq!(
            manifest_seeds(super::EXTRA_FUNCTIONS, PAL, "P2"),
            [0xac16_a090, 0xac16_a86c, 0xac16_a190]
        );
        assert!(manifest_seeds(super::EXTRA_FUNCTIONS, "other-image-hash", "P1").is_empty());
        assert!(manifest_seeds(super::EXTRA_FUNCTIONS, PAL, "P3").is_empty());
    }

    #[test]
    fn extra_function_manifest_ignores_hash_mismatch_and_malformed_rows() {
        let manifest = concat!(
            "# functions.extra/v1\n",
            "wrong\tP1\t0x8c18657c\twrong image\n",
            "8a6f\tP1\tnot-an-address\tbad address\n",
            "8a6f\tP2\t0x8c18657c\twrong address space\n",
            "8a6f\tP1\t0x8c18657c\tvalid row\n"
        );
        assert_eq!(manifest_seeds(manifest, "8a6f", "P1"), [0x8c18_657c]);
    }

    #[test]
    fn p2_discovery_keeps_relative_addresses_and_p1_return_register() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let next_offset = (P2_NEXT_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; next_offset + 4];
        let words = [0xB002u16, 0xC701, 0x000B, 0x0009, 0x000B, 0x0009];
        for (index, word) in words.iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        for (index, word) in [0x000Bu16, 0x0009].iter().enumerate() {
            image[next_offset + index * 2..next_offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }

        let functions = super::p2_seed_functions(
            &image,
            8,
            "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33",
        );
        assert_eq!(
            functions.iter().map(|function| function.entry).collect::<Vec<_>>(),
            [P2_ENTRY, P2_ENTRY + 8, P2_NEXT_ENTRY, 0xAC16_A190]
        );
        let caller = crate::sh4::emit::emit_function(&functions[0]);
        let callee = crate::sh4::emit::emit_function(&functions[1]);
        assert!(caller.contains("cpu.pr = 0xac16a094;"));
        assert!(caller.contains("cpu.r[0] = 0xac16a098u32;"), "{caller}");
        assert!(!caller.contains("cpu.aot_fault"), "{caller}");
        assert!(caller.contains("cpu.pc = 0xac16a098;"));
        assert!(callee.contains("cpu.pc = cpu.pr;"));
        assert!(!caller.contains("0x8c16a"));
    }

    #[test]
    fn generated_dispatch_uses_o1_p1_table_and_part_entries() {
        let src = super::build_generated_dispatch_source(3, "sega-gt-eu-1.000", "deadbeef");
        assert!(src.contains("mod part_000;\nmod part_001;\nmod part_002;"));
        assert!(src.contains("OnceLock"));
        assert!(src.contains("part_000::ENTRIES"));
        assert!(src.contains("part_002::ENTRIES"));
        assert!(src.contains("0x8C00_0000") && src.contains("0x8C20_0000"));
        assert!(src.contains("binary_search_by_key"));
        assert!(!src.contains("part_000::lookup("));
    }

    #[test]
    fn p2_native_emits_movw_store_disp_r0_without_interpreter_fallback() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0x81F2u16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains(
            "cpu.mem.write16(cpu.r[15].wrapping_add(0x4u32), cpu.r[0] as u16);"
        ));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn p2_native_emits_movw_load_disp_r0_without_interpreter_fallback() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0x85F2u16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains(
            "cpu.r[0] = cpu.mem.read16(cpu.r[15].wrapping_add(0x4u32)) as i16 as i32 as u32;"
        ));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn native_emits_fmov_store_decrement_from_the_active_register_bank() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0xFFFBu16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains("aot_fmov_store_dec(cpu, 15, 15)"));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn native_emits_fmov_load_with_width_and_active_bank_semantics() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0xFD08u16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains("aot_fmov_load_rn(cpu, 13, 0)"));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn native_emits_fmov_store_r0_from_the_active_register_bank() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0xFDD7u16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains("aot_fmov_store_r0(cpu, 13, 13)"));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn native_emits_tst_imm_against_r0_without_interpreter_fallback() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0xC820u16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains("cpu.set_t((cpu.r[0] & 0x20u32) == 0);"));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }

    #[test]
    fn native_emits_movt_from_the_t_flag_without_interpreter_fallback() {
        let offset = (P2_ENTRY - P2_BASE) as usize;
        let mut image = vec![0; offset + 6];
        for (index, word) in [0x0229u16, 0x000B, 0x0009].iter().enumerate() {
            image[offset + index * 2..offset + index * 2 + 2]
                .copy_from_slice(&word.to_le_bytes());
        }
        let function = super::p2_seed_functions(&image, 1, "8a6f63403df9e7be7bbf9b085f4d44f96b7fc03fa3760ec395e883350e22fb33").remove(0);
        let generated = crate::sh4::emit::emit_function(&function);
        assert!(generated.contains("cpu.r[2] = cpu.t() as u32;"));
        assert!(!generated.contains("cpu.aot_fault"), "{generated}");
    }
}

fn translation_seeds(seeds: Option<&str>, base: u32, data: &[u8], sha: &str) -> Vec<u32> {
    let candidates = function_seeds(seeds, base, data);
    // Keep boot and bootstrap first, then verified entries. Sorting by PC
    // lets low-address scan candidates consume the entire function budget.
    let mut p1_seeds = candidates[..2].to_vec();
    p1_seeds.extend(manifest_seeds(EXTRA_FUNCTIONS, sha, "P1"));
    // The interrupt vector jumps here through its relocated literal. Seed the
    // handler explicitly so its body is translated even though the edge is
    // only present in the copied runtime vector.
    p1_seeds.push(PAL_VECTOR_RELOCATED_LITERAL);
    p1_seeds.extend_from_slice(&candidates[2..]);
    let mut seen = std::collections::BTreeSet::new();
    p1_seeds.retain(|pc| seen.insert(*pc));
    p1_seeds
}

/// Traduce il codice SH-4 del disco in moduli Rust, uno per gruppo di
/// funzioni, dentro `src_dir`. Il modulo prodotto è la copia locale del gioco:
/// non va distribuito, si rigenera con `--prepare`.
fn build_generated_dispatch_source(num_parts: usize, revision: &str, sha256: &str) -> String {
    build_generated_dispatch_source_with_mode(num_parts, revision, sha256, false)
}

pub(crate) fn build_generated_crate_dispatch_source(
    num_parts: usize,
    revision: &str,
    sha256: &str,
) -> String {
    build_generated_dispatch_source_with_mode(num_parts, revision, sha256, true)
}

fn build_generated_dispatch_source_with_mode(
    num_parts: usize,
    revision: &str,
    sha256: &str,
    external_crates: bool,
) -> String {
    let mut gen = format!(
        "// Generato dal traduttore SH-4 → Rust dalla copia {revision} ({sha256}).\n\
         // È la copia locale del gioco: non va distribuita.\n\
         use std::sync::OnceLock;\n\
         use crate::dc::Cpu;\n\n"
    );
    if !external_crates {
        for i in 0..num_parts {
            gen.push_str(&format!("mod part_{i:03};\n"));
        }
    }
    gen.push_str(
        "\nconst P1_START: u32 = 0x8C00_0000;\n\
         const P1_END: u32 = 0x8C20_0000;\n\
         const P1_SLOTS: usize = ((P1_END - P1_START) >> 1) as usize;\n\n\
         struct DispatchTable {\n\
             p1: Box<[Option<fn(&mut Cpu)>]>,\n\
             other: Vec<(u32, fn(&mut Cpu))>,\n\
         }\n\n\
         static DISPATCH: OnceLock<DispatchTable> = OnceLock::new();\n\n\
         fn dispatch_table() -> &'static DispatchTable {\n\
             DISPATCH.get_or_init(|| {\n\
                 let mut p1 = vec![None; P1_SLOTS].into_boxed_slice();\n\
                 let mut other: Vec<(u32, fn(&mut Cpu))> = Vec::new();\n\
                 let parts: &[&[(u32, fn(&mut Cpu))]] = &[\n",
    );
    for i in 0..num_parts {
        gen.push_str(&format!("            part_{i:03}::ENTRIES,\n"));
    }
    gen.push_str(
        "        ];\n\
                 for entries in parts {\n\
                     for &(addr, f) in *entries {\n\
                         if (addr & 1) == 0 && (P1_START..P1_END).contains(&addr) {\n\
                             let slot = ((addr - P1_START) >> 1) as usize;\n\
                             if p1[slot].is_none() {\n\
                                 p1[slot] = Some(f);\n\
                             }\n\
                         } else {\n\
                             other.push((addr, f));\n\
                         }\n\
                     }\n\
                 }\n\
                 other.sort_by_key(|&(addr, _)| addr);\n\
                 other.dedup_by_key(|e| e.0);\n\
                 DispatchTable { p1, other }\n\
             })\n\
         }\n\n\
         #[inline]\n\
         pub fn p1_table() -> &'static [Option<fn(&mut Cpu)>] {\n\
             &dispatch_table().p1\n\
         }\n\n\
         #[inline]\n\
         pub fn lookup(addr: u32) -> Option<fn(&mut Cpu)> {\n\
             let table = dispatch_table();\n\
             if (addr & 1) == 0 && (P1_START..P1_END).contains(&addr) {\n\
                 return table.p1[((addr - P1_START) >> 1) as usize];\n\
             }\n\
             table.other.binary_search_by_key(&addr, |&(a, _)| a).ok().map(|i| table.other[i].1)\n\
         }\n",
    );
    gen
}

fn translate(disc_path: &str, src_dir: &str, max_functions: usize, seeds: Option<&str>) {
    let program = match verify::load(disc_path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    if !program.is_known() {
        eprintln!("copia non riconosciuta: nessun modulo generato");
        return;
    }
    let data = &program.data;
    let base = 0x8C01_0000u32;
    let p1_seeds = translation_seeds(seeds, base, data, &program.sha256);
    let p1_functions = sh4::discover::discover_from(data, base, &p1_seeds, max_functions);
    let p2_functions = p2_seed_functions(data, max_functions, &program.sha256);
    let vector_function = runtime_vector_function(data);
    let rte_vector_function = runtime_rte_vector_function(data);
    println!(
        "pass indirizzi: P1 {} funzioni, P2 {} funzioni, vettori runtime {}+{} (max_functions={} applicato separatamente per spazio indirizzi)",
        p1_functions.len(),
        p2_functions.len(),
        if vector_function.is_some() { 1 } else { 0 },
        if rte_vector_function.is_some() { 1 } else { 0 },
        max_functions
    );
    let mut functions = p1_functions;
    functions.extend(p2_functions);
    if let Some(vector) = vector_function {
        functions.push(vector);
    }
    if let Some(rte_vector) = rte_vector_function {
        functions.push(rte_vector);
    }
    let dir = std::path::Path::new(src_dir).join("gen");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("cartella non creata: {e}");
        return;
    }
    // i moduli vecchi non devono restare in giro
    if let Ok(old) = std::fs::read_dir(&dir) {
        for f in old.flatten() {
            let _ = std::fs::remove_file(f.path());
        }
    }

    const MAX_LINES: usize = 25_000;
    let mut parts: Vec<Vec<(u32, u32)>> = Vec::new();
    let mut text = sh4::emit::header();
    let mut lines = text.lines().count();
    let mut current: Vec<(u32, u32)> = Vec::new();
    let write = |idx: usize, text: &str| -> bool {
        match std::fs::write(dir.join(format!("part_{idx:03}.rs")), text) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("scrittura fallita: {e}");
                false
            }
        }
    };

    for f in &functions {
        // Only the copied exception vector, its relocated handler and the
        // observed FPU wrapper use the full context forms; keep the rest
        // conservative so the known boot path stays byte-identical.
        let context_ops =
            f.entry == PAL_VECTOR_RELOCATED_LITERAL || f.entry == PAL_VECTOR_FPU_WRAPPER;
        let code = sh4::emit::emit_function_with(f, context_ops);
        let n = code.lines().count();
        if !current.is_empty() && lines + n > MAX_LINES {
            current.sort_by_key(|(addr, _)| *addr);
            current.dedup_by_key(|(addr, _)| *addr);
            text.push_str(&sh4::emit::entries_table(&current));
            if !write(parts.len(), &text) {
                return;
            }
            parts.push(std::mem::take(&mut current));
            text = sh4::emit::header();
            lines = text.lines().count();
        }
        text.push_str(&code);
        lines += n;
        current.extend(f.blocks.iter().map(|block| (block.addr, f.entry)));
    }
    if !current.is_empty() {
        current.sort_by_key(|(addr, _)| *addr);
        current.dedup_by_key(|(addr, _)| *addr);
        text.push_str(&sh4::emit::entries_table(&current));
        if !write(parts.len(), &text) {
            return;
        }
        parts.push(current);
    }

    let gen = build_generated_dispatch_source(parts.len(), &program.revision, &program.sha256);
    if let Err(e) = std::fs::write(dir.join("generated.rs"), &gen) {
        eprintln!("scrittura fallita: {e}");
        return;
    }
    if let Err(e) = std::fs::write(dir.join("stamp.txt"), &program.sha256) {
        eprintln!("scrittura fallita: {e}");
        return;
    }
    println!(
        "tradotte {} funzioni in {} moduli dentro {} (copia {})",
        functions.len(),
        parts.len(),
        dir.display(),
        program.revision
    );
}

/// Translates `1ST_READ.BIN` into parallel standalone Rust library crates under
/// `{workspace_root}/gen_crates/part_000..part_NNN` so `cargo` compiles every
/// partition concurrently across all CPU cores and caches them across runtime-only updates.
pub(crate) fn translate_crates(
    disc_path: &str,
    workspace_root: &std::path::Path,
    max_functions: usize,
    seeds: Option<&str>,
) -> Result<usize, String> {
    let program = verify::load(disc_path)?;
    if !program.is_known() {
        return Err("copia non riconosciuta: nessun modulo generato".to_owned());
    }
    let data = &program.data;
    let base = 0x8C01_0000u32;
    let p1_seeds = translation_seeds(seeds, base, data, &program.sha256);
    let p1_functions = sh4::discover::discover_from(data, base, &p1_seeds, max_functions);
    let p2_functions = p2_seed_functions(data, max_functions, &program.sha256);
    let vector_function = runtime_vector_function(data);
    let rte_vector_function = runtime_rte_vector_function(data);
    println!(
        "pass indirizzi: P1 {} funzioni, P2 {} funzioni, vettori runtime {}+{} (max_functions={} applicato separatamente per spazio indirizzi)",
        p1_functions.len(),
        p2_functions.len(),
        if vector_function.is_some() { 1 } else { 0 },
        if rte_vector_function.is_some() { 1 } else { 0 },
        max_functions
    );
    let mut functions = p1_functions;
    functions.extend(p2_functions);
    if let Some(vector) = vector_function {
        functions.push(vector);
    }
    if let Some(rte_vector) = rte_vector_function {
        functions.push(rte_vector);
    }

    const TARGET_CRATES: usize = 32;
    let num_crates = TARGET_CRATES.min(functions.len().max(1));
    let mut buckets: Vec<Vec<usize>> = (0..num_crates).map(|_| Vec::new()).collect();
    // Round-robin distribution balances large and small functions across all crates.
    for idx in 0..functions.len() {
        buckets[idx % num_crates].push(idx);
    }

    let crates_dir = workspace_root.join("gen_crates");
    std::fs::create_dir_all(&crates_dir).map_err(|e| e.to_string())?;
    let gen_dir = workspace_root.join("src").join("gen");
    std::fs::create_dir_all(&gen_dir).map_err(|e| e.to_string())?;
    // Remove any legacy inline part_*.rs files from single-crate builds.
    if let Ok(old) = std::fs::read_dir(&gen_dir) {
        for entry in old.flatten() {
            if entry.file_name().to_string_lossy().starts_with("part_") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    let write_if_changed = |path: &std::path::Path, content: &str| -> Result<(), String> {
        if std::fs::read_to_string(path).ok().as_deref() == Some(content) {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, content).map_err(|e| e.to_string())
    };

    for (crate_idx, func_indices) in buckets.iter().enumerate() {
        let crate_name = format!("part_{crate_idx:03}");
        let crate_root = crates_dir.join(&crate_name);
        let manifest = format!(
            "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nsegagt-core = {{ path = \"../../core\" }}\n"
        );
        write_if_changed(&crate_root.join("Cargo.toml"), &manifest)?;

        let mut text = sh4::emit::header_for("segagt_core");
        let mut entries: Vec<(u32, u32)> = Vec::new();
        for &fi in func_indices {
            let f = &functions[fi];
            let context_ops =
                f.entry == PAL_VECTOR_RELOCATED_LITERAL || f.entry == PAL_VECTOR_FPU_WRAPPER;
            text.push_str(&sh4::emit::emit_function_with(f, context_ops));
            entries.extend(f.blocks.iter().map(|block| (block.addr, f.entry)));
        }
        entries.sort_by_key(|(addr, _)| *addr);
        entries.dedup_by_key(|(addr, _)| *addr);
        text.push_str(&sh4::emit::entries_table(&entries));
        write_if_changed(&crate_root.join("src").join("lib.rs"), &text)?;
    }

    let gen_src = build_generated_crate_dispatch_source(num_crates, &program.revision, &program.sha256);
    write_if_changed(&gen_dir.join("generated.rs"), &gen_src)?;
    write_if_changed(&gen_dir.join("stamp.txt"), &program.sha256)?;
    println!(
        "tradotte {} funzioni in {} crate paralleli dentro {} (copia {})",
        functions.len(),
        num_crates,
        crates_dir.display(),
        program.revision
    );
    Ok(num_crates)
}

/// Passo di preparazione senza finestra, come lo esegue RecompLauncher:
/// verifica la copia, la registra sotto `RECOMPLAUNCHER_DATA` e non compila
/// nulla (il programma distribuito legge il disco all'avvio). La seconda
/// apertura riusa il risultato. Stampa righe `progress`, che il launcher legge.
fn setup(disc_path: &str) {
    println!("progress 0.1 Checking your copy");
    let program = match verify::load(disc_path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            println!("wrong-input game That file could not be read as a Dreamcast disc image. Pick your own .nrg or .iso copy.");
            std::process::exit(1);
        }
    };
    if !program.is_known() {
        println!(
            "wrong-input game Not a verified copy: 1ST_READ.BIN sha256 is {}.",
            program.sha256
        );
        std::process::exit(1);
    }
    println!("progress 0.6 {} ({} bytes)", program.revision, program.data.len());

    let cache = data_dir().join("cache");
    if let Err(e) = std::fs::create_dir_all(&cache) {
        println!("Cannot write the cache folder: {e}");
        std::process::exit(1);
    }
    let stamp = cache.join("disc.txt");
    let line = format!("{}\t{}\t{}\n", program.revision, program.sha256, program.data.len());
    let same = std::fs::read_to_string(&stamp).map(|t| t == line).unwrap_or(false);
    if same {
        println!("progress 1.0 Already prepared for this copy");
        return;
    }
    if let Err(e) = std::fs::write(&stamp, &line) {
        println!("Cannot write the cache: {e}");
        std::process::exit(1);
    }
    println!("progress 1.0 Ready");
}

/// Genera il modulo del gioco dalla copia verificata e lo compila in nativo.
fn prepare(disc_path: &str, max_functions: usize, seeds: Option<&str>) {
    let program = match verify::load(disc_path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    println!("copia: {} ({} byte)", program.revision, program.data.len());
    if !program.is_known() {
        eprintln!("copia non riconosciuta: il modulo non viene generato");
        return;
    }
    translate(disc_path, "src", max_functions, seeds);

    // Il programma non può ricompilare se stesso mentre è in esecuzione: su
    // Windows il file .exe in uso non si può sostituire. Genera e poi compila
    // con un comando separato.
    println!("modulo generato in src/gen/.");
    println!("ora compila con: cargo build --release");
    println!("traccia interprete: --trace N; confronto: --check-trace FILE");
    println!("traccia nativa: --native-trace N; confronto: --check-native-trace FILE");
}

/// Produce la traccia di esecuzione del runtime e la salva.
fn trace_to_file(disc_path: &str, steps: u64, every: u64, out: Option<&str>, native: bool) {
    let trace = if native { verify::trace_native(disc_path, steps, every) } else { verify::trace(disc_path, steps, every) };
    match trace {
        Ok(lines) => {
            let text = lines.join("\n") + "\n";
            match out {
                Some(path) => match std::fs::write(path, &text) {
                    Ok(()) => println!("traccia di {} checkpoint scritta in {path}", lines.len() - 1),
                    Err(e) => eprintln!("traccia non scritta: {e}"),
                },
                None => print!("{text}"),
            }
        }
        Err(e) => {
            eprintln!("{e}");
            if native {
                std::process::exit(1);
            }
        }
    }
}

/// Confronta la traccia del runtime con quella di riferimento (Flycast, stessa
/// copia). Esce con codice 1 se c'è una divergenza.
fn check_trace(disc_path: &str, path: &str, native: bool) {
    let Ok(text) = std::fs::read_to_string(path) else {
        eprintln!("traccia di riferimento non letta: {path}");
        std::process::exit(1);
    };
    let expected: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let head = expected.first().cloned().unwrap_or_default();
    let read_u64 = |key: &str, fallback: u64| -> u64 {
        head.split(&format!("\"{key}\":\""))
            .nth(1)
            .and_then(|r| r.split('"').next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(fallback)
    };
    let steps = read_u64("steps", 5_000_000);
    let every = read_u64("every", 200_000).max(1);

    let actual = match if native {
        verify::trace_native(disc_path, steps, every)
    } else {
        verify::trace(disc_path, steps, every)
    } {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    match verify::compare(&expected, &actual) {
        Ok(n) => println!("traccia identica al riferimento su {n} checkpoint ({steps} istruzioni)"),
        Err(e) => {
            eprintln!("tracce diverse: {e}");
            std::process::exit(1);
        }
    }
}


/// Prova differenziale: per alcune funzioni confronta il risultato del codice
/// tradotto con quello dell'interprete, a parità di stato iniziale.
fn diff_test(disc_path: &str, samples: usize, seeds: Option<&str>) {
    let Some(data) = load_program(disc_path) else {
        eprintln!("programma non caricato");
        return;
    };
    let base = 0x8C01_0000u32;
    let functions = sh4::discover::discover_from(&data, base, &function_seeds(seeds, base, &data), samples);
    const SENTINEL: u32 = 0x8CFF_FFF0;
    let (mut tested, mut equal, mut skipped, mut untranslated) = (0, 0, 0, 0);
    for f in functions.iter() {
        if gen::lookup(f.entry).is_none() {
            untranslated += 1;
            continue;
        }
        let (Ok(mut a), Ok(mut b)) = (game::Game::boot(disc_path), game::Game::boot(disc_path)) else {
            eprintln!("avvio non riuscito");
            return;
        };
        for g in [&mut a, &mut b] {
            for i in 0..16 {
                g.cpu.r[i] = 0x1234_5670u32.wrapping_add(i as u32);
            }
            g.cpu.r[15] = 0x8CFF_F000;
            g.cpu.pr = SENTINEL;
            g.cpu.pc = f.entry;
        }
        // A: interprete, fino al ritorno
        let mut steps = 0u64;
        let mut used_bios = false;
        while a.cpu.pc != SENTINEL && steps < 200_000 {
            if a.bios.dispatch(&mut a.cpu, &mut a.disc) {
                used_bios = true;
                continue;
            }
            a.cpu.step();
            // Come nel runtime, ogni passo avanza il tempo video: senza questo
            // il contatore TMU letto dal guest diverge da quello del codice AOT.
            a.cpu.mem.tick_video(1);
            steps += 1;
        }
        // il codice tradotto non passa ancora dalle chiamate al BIOS
        if a.cpu.pc != SENTINEL || used_bios {
            skipped += 1;
            continue;
        }
        // B: solo codice tradotto, con lo stesso dispatcher del runtime: ogni
        // blocco AOT richiama il codice chiamato, che resta AOT.
        let mut native_ok = true;
        while b.cpu.pc != SENTINEL && b.cpu.steps < 2_000_000 {
            let pc = b.cpu.pc;
            let Some(f) = gen::lookup(pc) else {
                native_ok = false;
                break;
            };
            b.cpu.pc = pc;
            b.cpu.mem.pc = pc;
            f(&mut b.cpu);
            if b.cpu.aot_fault.take().is_some() {
                native_ok = false;
                break;
            }
        }
        if !native_ok || b.cpu.pc != SENTINEL {
            skipped += 1;
            continue;
        }
        tested += 1;
        let same = a.cpu.r == b.cpu.r
            && a.cpu.mach == b.cpu.mach
            && a.cpu.macl == b.cpu.macl
            && a.cpu.sr == b.cpu.sr
            && a.cpu.mem.ram[..0x10_0000] == b.cpu.mem.ram[..0x10_0000];
        if same {
            equal += 1;
        } else {
            println!("  differenza nella funzione 0x{:08x}", f.entry);
            // Il punto esatto: i registri che non coincidono, i due PC finali
            // e la prima parola di RAM diversa.
            for i in 0..16 {
                if a.cpu.r[i] != b.cpu.r[i] {
                    println!(
                        "    r{i}: interprete 0x{:08x} nativo 0x{:08x}",
                        a.cpu.r[i], b.cpu.r[i]
                    );
                }
            }
            println!(
                "    pc: interprete 0x{:08x} nativo 0x{:08x} (istruzioni {} e {})",
                a.cpu.pc, b.cpu.pc, a.cpu.steps, b.cpu.steps
            );
            for (i, (x, y)) in a.cpu.mem.ram.iter().zip(b.cpu.mem.ram.iter()).enumerate() {
                if x != y {
                    println!(
                        "    RAM 0x{:08x}: interprete 0x{:02x} nativo 0x{:02x}",
                        i, x, y
                    );
                    break;
                }
            }
        }
    }
    println!(
        "funzioni confrontate: {tested}, identiche: {equal}, saltate: {skipped}, non tradotte: {untranslated}"
    );
}

/// Gara di pratica giocabile con la tastiera: frecce per sterzo e freno,
/// su per l'acceleratore, Esc per uscire. È il ripiego dichiarato finché
/// Maple e PowerVR2 non sono emulati.
fn run_play(_disc_path: &str) {
    let window = platform::Window::open("Sega GT - gara di pratica", WIDTH, HEIGHT, false);
    let Some(c) = canvas::Canvas::new(WIDTH, HEIGHT) else { return };
    let mut car = drive::Car::new();
    let dt = 1.0 / 60.0;
    loop {
        if platform::key_down(0x1B) {
            break;
        }
        let up = platform::key_down(0x26);
        let down = platform::key_down(0x28);
        let left = platform::key_down(0x25);
        let right = platform::key_down(0x27);
        let input = drive::Input {
            throttle: if up { 1.0 } else { 0.0 },
            brake: if down { 1.0 } else { 0.0 },
            steer: (right as i32 - left as i32) as f32,
        };
        car.step(input, dt);
        drive::draw_hud(&c, &car);
        if let Some(w) = &window {
            if w.pump() {
                break;
            }
            w.present(&c.pixels(), WIDTH, HEIGHT);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Esegue il binario originale: stato vivo a schermo, screenshot e self-test.
/// La vecchia gara ricostruita è stata rimossa: non è avvio, self-test,
/// screenshot né output di release.
fn run_app(
    disc_path: &str,
    shot: Option<String>,
    frame_out: Option<String>,
    self_test: Option<String>,
    native_window: bool,
) {
    // Un controllo automatico passa solo --self-test: nessuna finestra.
    if shot.is_none() && frame_out.is_none() {
        if let Some(path) = &self_test {
            let mut g = match game::Game::boot(disc_path) {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("{e}");
                    write_self_test_failure(path, &format!("game disc could not be loaded: {e}"));
                    return;
                }
            };
            // The boot self-test must exercise the stamped AOT path only.
            // Missing translations stop the original boot; the practice demo below remains separate.
            g.run_native(60_000_000);
            // Gara di pratica nativa con input scriptato: misura dallo stato
            // della vettura finché Maple e PowerVR2 non sono emulati.
            let outcome = match canvas::Canvas::new(WIDTH, HEIGHT) {
                Some(c) => drive::scripted_run(&c),
                None => {
                    write_self_test_failure(path, "no drawing surface for the practice race; boot, move, act and HUD are reported as failed");
                    return;
                }
            };
            view::write_self_test(path, &g, &outcome);
            for line in g.status_lines() {
                println!("{line}");
            }
            println!(
                "gara di pratica: {:.1} m, {:.1} km/h, marcia {}, {} RPM, sterzo {:.1} deg, frenata -{:.1} km/h, HUD {} elementi/{} pixel",
                outcome.distance_m,
                outcome.peak_kmh,
                outcome.gear + 1,
                outcome.peak_rpm,
                outcome.steer_deg,
                outcome.brake_drop_kmh,
                outcome.hud_items,
                outcome.hud_pixels
            );
            return;
        }
    }

    if std::env::args().any(|a| a == "--play") {
        run_play(disc_path);
        return;
    }

    let background = shot.is_some() || frame_out.is_some();
    let (win_w, win_h) = if background {
        (WIDTH, HEIGHT)
    } else {
        match std::env::var("SEGAGT_RESOLUTION").ok().as_deref() {
            Some("640x480") => (640, 480),
            Some("1280x720") => (1280, 720),
            Some("1920x1080") => (1920, 1080),
            _ => (960, 720),
        }
    };
    let mut window = platform::Window::open(
        "Curvafaro - Sega GT",
        win_w,
        win_h,
        background,
    );
    let canvas = canvas::Canvas::new(WIDTH, HEIGHT);

    let mut g = match game::Game::boot(disc_path) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("{e}");
            let c = match &canvas {
                Some(c) => c,
                None => return,
            };
            c.fill(0, 0, WIDTH, HEIGHT, 0x0E1218);
            c.text_scaled(40, 40, "SEGA GT", 0xFFC21A, 6);
            c.text_scaled(44, 90, "THE GAME DISC WAS NOT FOUND", 0xFF5A3C, 2);
            c.text_scaled(44, 130, "PUT YOUR OWN COPY NEXT TO THE PROGRAM OR PASS --DISC", 0xE8EEF8, 1);
            if let Some(path) = &shot {
                let _ = png::save(path, WIDTH as u32, HEIGHT as u32, &c.pixels());
            }
            if let Some(path) = &self_test {
                write_self_test_failure(path, &format!("game disc could not be loaded: {e}"));
            }
            return;
        }
    };

    // 2.000.000 istruzioni = un frame video del runtime. Per lo screenshot si
    // ferma dopo 120 frame; senza l'opzione la finestra resta aperta.
    let total_frames: u32 = if shot.is_some() || frame_out.is_some() { 120 } else { u32::MAX };
    let mut settings_overlay = settings::SettingsOverlay::load(&data_dir());
    let mut audio_out = if !background { audio::Output::open() } else { None };
    let mut gpu = if !background {
        window.as_ref().and_then(|w| {
            match gpu::GpuRenderer::for_hwnd(w.raw_hwnd(), win_w as u32, win_h as u32) {
                Ok(r) => {
                    let info = gpu::GpuBackend::info(&r);
                    eprintln!(
                        "GPU backend: {} ({}, {} MB VRAM, DLSS: {})",
                        info.backend,
                        info.adapter_name,
                        info.vram_mb,
                        info.dlss.label()
                    );
                    Some(r)
                }
                Err(err) => {
                    eprintln!("GPU init skipped ({err}); using CPU software renderer.");
                    None
                }
            }
        })
    } else {
        None
    };
    let gpu_probe_info = gpu
        .as_ref()
        .map(|r| gpu::GpuBackend::info(r).clone())
        .unwrap_or_else(gpu::GpuRenderer::probe_info);

    const SETTINGS_INPUT_KEYS: [i32; 17] = [
        0x78, 0x1B, 0x25, 0x27, 0x26, 0x28, 0x0D, // F9, Escape, arrows, Enter
        0x5A, 0x20, 0x58, 0x08, 0x41, 0x53, 0x57, 0xA1, 0x51, 0xA0, // Maple bindings
    ];
    let mut suppress_held_keys = [false; SETTINGS_INPUT_KEYS.len()];
    let mut fps_mark = std::time::Instant::now();
    let mut fps_frames = 0u32;
    let mut fps_display = 0.0f64;
    let mut last_title_mark = std::time::Instant::now();
    let mut last_title_frame = u64::MAX;
    let mut stop_logged = false;
    let probe_camera = std::env::var("SEGAGT_PROBE_CAMERA")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let test_wide_scan = std::env::var("SEGAGT_TEST_WIDE_ADDR")
        .map(|s| s.trim().eq_ignore_ascii_case("scan"))
        .unwrap_or(false);
    let test_wide_addr: Option<u32> = std::env::var("SEGAGT_TEST_WIDE_ADDR")
        .ok()
        .and_then(|s| {
            let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
            u32::from_str_radix(t, 16).ok()
        });
    let test_wide_mul: f32 = std::env::var("SEGAGT_TEST_WIDE_MUL")
        .ok()
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.05 && *v < 10.0)
        .unwrap_or(0.75);
    let mut test_wide_applied = false;
    let mut probe_camera_tracker = gpu::motion::CameraMotionTracker::new();
    let mut probe_camera_last_scene = 0u64;
    let black_frame = vec![0xFF00_0000u32; (WIDTH * HEIGHT) as usize];

    for _frame in 0..total_frames {
        let frame_start = std::time::Instant::now();
        // Screenshot checks need 120 rendered frames, not 120 full instruction
        // batches; keep the run under the checker's startup time limit.
        let fixed_shot = shot.is_some() || frame_out.is_some();
        let steps = if fixed_shot { 500_000 } else { 4_000_000 };
        let mut settings_blocked_frame = false;
        let use_gpu = !background
            && gpu.is_some()
            && settings_overlay.config.renderer == settings::RendererMode::GpuD3D11;
        g.cpu.mem.gpu_scene_only = use_gpu;

        if !background {
            let was_open = settings_overlay.is_open();
            let down = SETTINGS_INPUT_KEYS.map(platform::key_down);
            settings_overlay.update(std::array::from_fn(|index| down[index]));
            if settings_overlay.take_quit_requested() {
                break;
            }
            let menu_active = was_open || settings_overlay.is_open();
            if menu_active {
                for (blocked, is_down) in suppress_held_keys.iter_mut().zip(down) {
                    *blocked |= is_down;
                }
            } else {
                for (blocked, is_down) in suppress_held_keys.iter_mut().zip(down) {
                    if !is_down {
                        *blocked = false;
                    }
                }
            }
            settings_blocked_frame = menu_active || suppress_held_keys.iter().any(|blocked| *blocked);
            if settings_overlay.is_open() && !was_open {
                g.cpu.mem.pad = dc::mem::Pad::new();
            }
            if !settings_blocked_frame {
                platform::poll_pad_from_input(
                    &mut g.cpu.mem.pad,
                    settings_overlay.config.gamepad_enabled,
                    settings_overlay.config.deadzone_pct,
                );
            }
        }
        if !settings_blocked_frame && g.stopped.is_none() {
            if native_window {
                if fixed_shot {
                    g.run_native(steps);
                } else {
                    g.run_native_frame(steps);
                }
            } else {
                g.run(steps);
            }
        }
        if !background && g.stopped.is_none() {
            let gain = audio::gain_for(
                settings_overlay.config.master_volume,
                settings_overlay.config.mute,
            );
            if let Some(out) = audio_out.as_mut() {
                if !g.cpu.mem.aica_regs.out.is_empty() {
                    out.push(&g.cpu.mem.aica_regs.out, gain);
                    g.cpu.mem.aica_regs.out.clear();
                }
                if !settings_blocked_frame {
                    out.pace(100);
                }
            } else {
                g.cpu.mem.aica_regs.out.clear();
            }
        }
        if let Some(reason) = g.stopped.as_deref() {
            if !stop_logged {
                stop_logged = true;
                let msg = format!(
                    "STOPPED: {reason}\nPC=0x{:08x} PR=0x{:08x} steps={} frame={}\nR0..R7={:08x?}\nR8..R15={:08x?}\n",
                    g.cpu.pc,
                    g.cpu.pr,
                    g.cpu.steps,
                    g.cpu.mem.video.frame,
                    &g.cpu.r[..8],
                    &g.cpu.r[8..16],
                );
                eprintln!("{msg}");
                let log_dir = data_dir().join("logs");
                let _ = std::fs::create_dir_all(&log_dir);
                let _ = std::fs::write(log_dir.join("last-stop.txt"), &msg);
            }
        }
        if !background {
            if let Some(w) = window.as_mut() {
                if w.pump() {
                    break;
                }
                w.set_fullscreen(settings_overlay.config.fullscreen);

                fps_frames += 1;
                let fps_dt = fps_mark.elapsed().as_secs_f64();
                if fps_dt >= 0.5 {
                    fps_display = fps_frames as f64 / fps_dt;
                    fps_frames = 0;
                    fps_mark = std::time::Instant::now();
                }

                let hud = settings::RuntimeHudInfo {
                    fps: fps_display,
                    tris: g.cpu.mem.last_ta_scene.as_ref().map(|s| s.stats.tris).unwrap_or(0),
                    vmu_reads: g.cpu.mem.vmu.reads,
                    vmu_writes: g.cpu.mem.vmu.writes,
                    gpu_active: use_gpu,
                    gpu_info: Some(gpu_probe_info.clone()),
                };

                let mut presented_gpu = false;
                if use_gpu {
                    if let Some(renderer) = gpu.as_mut() {
                        let cfg = settings_overlay.config.present_config();
                        let ov_buf = settings_overlay.render_argb_overlay_cached(&hud);
                        let ov_layer = ov_buf.map(|(pixels, ow, oh)| gpu::OverlayLayer {
                            pixels,
                            width: ow,
                            height: oh,
                        });
                        let res = if g.stopped.is_some() {
                            if let Some(c) = &canvas {
                                view::draw(c, &g, disc_path);
                                let px = c.pixels();
                                gpu::GpuBackend::present_framebuffer(renderer, &px, WIDTH as u32, HEIGHT as u32, &cfg, ov_layer)
                            } else {
                                Ok(())
                            }
                        } else if let Some(scene) = g.cpu.mem.last_ta_scene.as_ref().filter(|s| !s.batches.is_empty()) {
                            if !test_wide_applied && test_wide_scan && scene.stats.tris > 1500 {
                                test_wide_applied = true;
                                let ram = &g.cpu.mem.ram;
                                let mut hits = 0usize;
                                for off in (0..ram.len().saturating_sub(16)).step_by(4) {
                                    let a = f32::from_le_bytes([ram[off], ram[off + 1], ram[off + 2], ram[off + 3]]);
                                    let b = f32::from_le_bytes([ram[off + 4], ram[off + 5], ram[off + 6], ram[off + 7]]);
                                    let c = f32::from_le_bytes([ram[off + 8], ram[off + 9], ram[off + 10], ram[off + 11]]);
                                    let d = f32::from_le_bytes([ram[off + 12], ram[off + 13], ram[off + 14], ram[off + 15]]);
                                    if a == 640.0 && b == 480.0 && c == 320.0 && d == 240.0 {
                                        println!("[wide-scan] [640,480,320,240] at 0x{:08x}", 0x8C00_0000 + off as u32);
                                        hits += 1;
                                        if hits >= 20 { break; }
                                    }
                                }
                                println!("[wide-scan] done ({hits} hits at tris={})", scene.stats.tris);
                            }
                            if !test_wide_applied && scene.scene_id >= 10 {
                                if let Some(addr) = test_wide_addr {
                                    test_wide_applied = true;
                                    let off = (addr.wrapping_sub(0x8C00_0000)) as usize;
                                    if off + 4 <= g.cpu.mem.ram.len() {
                                        let before = f32::from_le_bytes([
                                            g.cpu.mem.ram[off],
                                            g.cpu.mem.ram[off + 1],
                                            g.cpu.mem.ram[off + 2],
                                            g.cpu.mem.ram[off + 3],
                                        ]);
                                        let after = before * test_wide_mul;
                                        g.cpu.mem.ram[off..off + 4].copy_from_slice(&after.to_le_bytes());
                                        println!("[wide-probe] addr=0x{addr:08x} before={before} after={after} mul={test_wide_mul}");
                                    } else {
                                        println!("[wide-probe] addr=0x{addr:08x} out of RAM range");
                                    }
                                }
                            }
                            let cam_m = gpu::motion::extract_sh4_xmtrx(&g.cpu.fr, &g.cpu.xf, g.cpu.fpscr);
                            #[cfg(windows)]
                            renderer.update_camera_matrix(cam_m);
                            if probe_camera && scene.scene_id != probe_camera_last_scene {
                                probe_camera_last_scene = scene.scene_id;
                                if scene.scene_id % 30 == 0 || scene.stats.tris > 500 {
                                    if let Some(m) = cam_m {
                                        let has_reproj = probe_camera_tracker.update(m).is_some();
                                        let fr = (g.cpu.fpscr & (1 << 21)) != 0;
                                        println!(
                                            "[cam-probe] scene={} tris={} pc=0x{:08x} fr={} reproj={} m=[{:.3},{:.3},{:.3},{:.3} | {:.3},{:.3},{:.3},{:.3} | {:.3},{:.3},{:.3},{:.3} | {:.3},{:.3},{:.3},{:.3}]",
                                            scene.scene_id,
                                            scene.stats.tris,
                                            g.cpu.pc,
                                            u8::from(fr),
                                            u8::from(has_reproj),
                                            m[0], m[1], m[2], m[3],
                                            m[4], m[5], m[6], m[7],
                                            m[8], m[9], m[10], m[11],
                                            m[12], m[13], m[14], m[15],
                                        );
                                    }
                                }
                            }
                            gpu::GpuBackend::present_scene(renderer, scene, &cfg, ov_layer)
                        } else if let Some(f) = &g.frame {
                            gpu::GpuBackend::present_framebuffer(renderer, &f.pixels, f.width, f.height, &cfg, ov_layer)
                        } else if !fixed_shot && g.stopped.is_none() {
                            // Keep blank display transitions between splashes, FMVs, and menus clean black
                            // instead of flashing the diagnostic status panel.
                            gpu::GpuBackend::present_framebuffer(
                                renderer,
                                &black_frame,
                                WIDTH as u32,
                                HEIGHT as u32,
                                &cfg,
                                ov_layer,
                            )
                        } else if let Some(c) = &canvas {
                            view::draw(c, &g, disc_path);
                            let px = c.pixels();
                            gpu::GpuBackend::present_framebuffer(renderer, &px, WIDTH as u32, HEIGHT as u32, &cfg, ov_layer)
                        } else {
                            Ok(())
                        };
                        if res.is_ok() {
                            presented_gpu = true;
                        }
                    }
                }

                if !presented_gpu {
                    let needs_overlay = settings_overlay.is_open() || settings_overlay.config.show_fps;
                    if g.stopped.is_some() {
                        if let Some(c) = &canvas {
                            view::draw(c, &g, disc_path);
                            if needs_overlay {
                                let base = c.pixels();
                                settings_overlay.draw_over(c, &base, WIDTH, HEIGHT, &hud);
                            }
                            w.present(&c.pixels(), WIDTH, HEIGHT);
                        }
                    } else if let Some(f) = &g.frame {
                        if needs_overlay {
                            if let Some(overlay_canvas) = canvas::Canvas::new(f.width as i32, f.height as i32) {
                                settings_overlay.draw_over(
                                    &overlay_canvas,
                                    &f.pixels,
                                    f.width as i32,
                                    f.height as i32,
                                    &hud,
                                );
                                w.present(&overlay_canvas.pixels(), f.width as i32, f.height as i32);
                            } else {
                                w.present(&f.pixels, f.width as i32, f.height as i32);
                            }
                        } else {
                            w.present(&f.pixels, f.width as i32, f.height as i32);
                        }
                    } else if !fixed_shot && g.stopped.is_none() {
                        if needs_overlay {
                            if let Some(overlay_canvas) = canvas::Canvas::new(WIDTH, HEIGHT) {
                                settings_overlay.draw_over(&overlay_canvas, &black_frame, WIDTH, HEIGHT, &hud);
                                w.present(&overlay_canvas.pixels(), WIDTH, HEIGHT);
                            } else {
                                w.present(&black_frame, WIDTH, HEIGHT);
                            }
                        } else {
                            w.present(&black_frame, WIDTH, HEIGHT);
                        }
                    } else if let Some(c) = &canvas {
                        view::draw(c, &g, disc_path);
                        if needs_overlay {
                            let base = c.pixels();
                            settings_overlay.draw_over(c, &base, WIDTH, HEIGHT, &hud);
                        }
                        w.present(&c.pixels(), WIDTH, HEIGHT);
                    }
                }
                if last_title_mark.elapsed().as_millis() >= 250 || g.cpu.mem.video.frame != last_title_frame {
                    last_title_mark = std::time::Instant::now();
                    last_title_frame = g.cpu.mem.video.frame;
                    let backend_tag = if presented_gpu {
                        format!(
                            "GPU {} {}",
                            settings_overlay.config.internal_scale.short_label(),
                            settings::upscaler_label(settings_overlay.config.upscaler)
                        )
                    } else {
                        "CPU SW".to_owned()
                    };
                    if let Some(reason) = g.stopped.as_deref() {
                        w.set_title(&format!(
                            "Curvafaro - Sega GT | STOPPED (ESC to close) | {reason}"
                        ));
                    } else {
                        w.set_title(&format!(
                            "Curvafaro - Sega GT | {} | {} | {:.1} fps | F9 Settings | frame {} | {}M instr | PC 0x{:08x}",
                            if native_window { "NATIVE x86-64" } else { "DIAG" },
                            backend_tag,
                            fps_display,
                            g.cpu.mem.video.frame,
                            g.cpu.steps / 1_000_000,
                            g.cpu.pc
                        ));
                    }
                }
            }
        } else if let Some(c) = &canvas {
            view::draw(c, &g, disc_path);
            // Se il guest ha abilitato il display, il frame originale va in
            // primo piano: e' la via 2D del PVR2 (dalla VRAM allo schermo).
            if let Some(f) = &g.frame {
                c.blit(&f.pixels, f.width as i32, f.height as i32, 0, 0);
            }
            if let Some(w) = &window {
                if w.pump() {
                    break;
                }
                w.present(&c.pixels(), WIDTH, HEIGHT);
            }
        } else if let Some(w) = &window {
            if w.pump() {
                break;
            }
        }
        if shot.is_none() && settings_overlay.config.frame_limit_60 && !use_gpu {
            let budget = Duration::from_micros(16_667);
            if let Some(rem) = budget.checked_sub(frame_start.elapsed()) {
                std::thread::sleep(rem);
            }
        }
        if g.stopped.is_some() {
            if fixed_shot || background {
                break;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    if let Some(path) = &frame_out {
        match &g.frame {
            Some(f) => match png::save(path, f.width, f.height, &f.pixels) {
                Ok(()) => println!("frame originale salvato in {path} ({}x{})", f.width, f.height),
                Err(e) => eprintln!("frame non salvato: {e}"),
            },
            None => println!("nessun frame del guest da salvare"),
        }
    }

    let pixels = canvas.as_ref().map(|c| c.pixels()).unwrap_or_default();
    if let Some(path) = &shot {
        if let Err(e) = png::save(path, WIDTH as u32, HEIGHT as u32, &pixels) {
            eprintln!("screenshot non salvato: {e}");
        } else {
            println!("screenshot salvato in {path}");
        }
    }

    if let Some(path) = &self_test {
        if let Some(c) = canvas::Canvas::new(WIDTH, HEIGHT) {
            let outcome = drive::scripted_run(&c);
            view::write_self_test(path, &g, &outcome);
        } else {
            write_self_test_failure(path, "no drawing surface; boot, move, act and HUD are reported as failed");
        }
    }

    for line in g.status_lines() {
        println!("{line}");
    }
}

/// Percorso relativo con separatori `/`, per confrontarlo con l'elenco.
fn rel_path(root: &std::path::Path, p: &std::path::Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect_files(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "target" | "dist" | ".godot" | "shots" | ".codegraph" | "graphify-out"
            ) {
                continue;
            }
            collect_files(root, &p, out);
        } else {
            out.push(rel_path(root, &p));
        }
    }
}

fn is_forbidden(path: &str) -> Option<&'static str> {
    const EXTS: &[&str] = &[
        "nrg", "gdi", "cdi", "chd", "iso", "bin", "dat", "raw", "elf", "gdr", "cue", "mdf",
        "mds", "7z", "rar", "zip",
    ];
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name == "dc_boot.bin" || name == "dc_flash.bin" {
        return Some("BIOS o flash della console");
    }
    if let Some(ext) = name.rsplit('.').next() {
        if EXTS.contains(&ext) {
            return Some("dump o archivio: estensione non ammessa");
        }
    }
    if lower.starts_with("src/gen/part_")
        || lower == "src/gen/generated.rs"
        || lower == "src/gen/stamp.txt"
        || lower.contains("godot-remake")
    {
        return Some("codice generato dal gioco o remake Godot");
    }
    None
}

/// Controllo prima della pubblicazione: l'albero deve contenere solo i file
/// dell'elenco esplicito, nessun dump, nessun asset, nessun modulo generato;
/// se c'e' un repository git, nessun file vietato deve comparire nella storia.
fn audit_release(root_arg: &str) {
    let root = std::path::Path::new(root_arg);
    println!("controllo di pubblicazione in {}", root.display());
    let mut problems: Vec<String> = Vec::new();

    let allow_path = root.join("RELEASE-ALLOWLIST.txt");
    let allow_text = match std::fs::read_to_string(&allow_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("elenco RELEASE-ALLOWLIST.txt non letto: {e}");
            std::process::exit(1);
        }
    };
    let mut allowed: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for line in allow_text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        allowed.insert(line.replace('\\', "/"));
    }

    let mut files = Vec::new();
    collect_files(root, root, &mut files);
    files.sort();

    for f in &files {
        if let Some(why) = is_forbidden(f) {
            problems.push(format!("vietato ({why}): {f}"));
        } else if !allowed.contains(f) {
            problems.push(format!("non nell'elenco dei file ammessi: {f}"));
        }
    }
    for a in &allowed {
        if !root.join(a).is_file() {
            problems.push(format!("ammesso ma assente: {a}"));
        }
    }

    let git_dir = root.join(".git");
    if git_dir.is_dir() {
        match std::process::Command::new("git")
            .args(["-C", root_arg, "log", "--all", "--pretty=format:", "--name-only"])
            .output()
        {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
                for line in text.lines() {
                    let line = line.trim().replace('\\', "/");
                    if line.is_empty() || !seen.insert(line.clone()) {
                        continue;
                    }
                    if let Some(why) = is_forbidden(&line) {
                        problems.push(format!("nella storia git ({why}): {line}"));
                    } else if !allowed.contains(&line) {
                        problems.push(format!("nella storia git, non ammesso: {line}"));
                    }
                }
            }
            Ok(out) => problems.push(format!(
                "git log non riuscito ({})",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => problems.push(format!("git non avviato: {e}")),
        }
    } else {
        println!("  git: nessun repository qui (storia da controllare nel clone di release)");
    }

    if problems.is_empty() {
        println!("  {} file, tutti ammessi, nessun dump o modulo generato", files.len());
        println!("PUBBLICAZIONE CONSENTITA dal controllo dei file.");
    } else {
        for p in &problems {
            println!("  - {p}");
        }
        println!("PUBBLICAZIONE BLOCCATA: {} problemi.", problems.len());
        std::process::exit(1);
    }
}

fn main() {
    dc::cpu::register_aot_lookup(gen::lookup);
    let args: Vec<String> = std::env::args().collect();
    let disc = arg_value(&args, "--disc").unwrap_or_else(default_disc);
    let started = Instant::now();

    if let Some(action) = args.get(1).map(String::as_str).filter(|a| matches!(*a, "--launcher-prepare" | "--launcher-start")) {
        let result = match arg_value(&args, "--disc") {
            Some(path) if action == "--launcher-prepare" => launcher::prepare(&path),
            Some(path) => launcher::start(&path),
            None => Err("wrong-input game Choose your own European Sega GT .nrg disc image.".to_owned()),
        };
        if let Err(message) = result {
            println!("{message}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--probe-disc") {
        probe_disc(&disc);
        return;
    }
    if args.iter().any(|a| a == "--verify-disc") {
        verify::report(&disc);
        return;
    }
    if args.iter().any(|a| a == "--mechanics") {
        match load_program(&disc) {
            Some(data) => mechanics::report(&data),
            None => eprintln!("programma non caricato"),
        }
        return;
    }
    if args.iter().any(|a| a == "--audit-release") {
        let root = arg_value(&args, "--audit-release")
            .filter(|v| !v.starts_with("--"))
            .unwrap_or_else(|| ".".to_string());
        audit_release(&root);
        return;
    }
    if args.iter().any(|a| a == "--setup") {
        setup(&disc);
        return;
    }
    if args.iter().any(|a| a == "--prepare") {
        let max: usize = arg_value(&args, "--max").and_then(|m| m.parse().ok()).unwrap_or(20000);
        prepare(&disc, max, arg_value(&args, "--functions").as_deref());
        return;
    }
    if let Some(path) = arg_value(&args, "--check-native-trace") {
        check_trace(&disc, &path, true);
        return;
    }
    if let Some(path) = arg_value(&args, "--check-trace") {
        check_trace(&disc, &path, false);
        return;
    }
    if let Some(n) = arg_value(&args, "--native-trace") {
        let steps: u64 = n.parse().unwrap_or(5_000_000);
        let every: u64 = arg_value(&args, "--every").and_then(|e| e.parse().ok()).unwrap_or(200_000);
        trace_to_file(&disc, steps, every, arg_value(&args, "--trace-out").as_deref(), true);
        return;
    }
    if let Some(n) = arg_value(&args, "--trace") {
        let steps: u64 = n.parse().unwrap_or(5_000_000);
        let every: u64 = arg_value(&args, "--every").and_then(|e| e.parse().ok()).unwrap_or(200_000);
        trace_to_file(&disc, steps, every, arg_value(&args, "--trace-out").as_deref(), false);
        return;
    }
    if let Some(tsv) = arg_value(&args, "--decode-check-insns") {
        decode_check_insns(&disc, &tsv);
        return;
    }
    if let Some(addr) = arg_value(&args, "--disasm") {
        let a = u32::from_str_radix(addr.trim_start_matches("0x"), 16).unwrap_or(0x8C01_0000);
        let count: u32 = arg_value(&args, "--count").and_then(|c| c.parse().ok()).unwrap_or(32);
        disasm(&disc, a, count);
        return;
    }
    if args.iter().any(|a| a == "--scan-thunks") {
        scan_thunks(&disc);
        return;
    }
    if let Some(steps) = arg_value(&args, "--boot") {
        let n: u64 = steps.parse().unwrap_or(5_000_000);
        let watch = arg_value(&args, "--watch")
            .and_then(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).ok());
        let dump = arg_value(&args, "--dump").and_then(|spec| {
            let (a, len) = spec.split_once(':')?;
            Some((
                u32::from_str_radix(a.trim_start_matches("0x"), 16).ok()?,
                u32::from_str_radix(len.trim_start_matches("0x"), 16).ok()?,
            ))
        });
        let start_after: Vec<u64> = arg_values(&args, "--start-after")
            .into_iter()
            .filter_map(|v| v.parse().ok())
            .collect();
        let presses: Vec<boot::ScriptInput> = arg_values(&args, "--press")
            .into_iter()
            .filter_map(|v| boot::parse_press_spec(&v))
            .collect();
        let snaps: Vec<(u64, String)> = arg_values(&args, "--snap")
            .into_iter()
            .filter_map(|v| boot::parse_snap_spec(&v))
            .collect();
        let frame = arg_value(&args, "--frame");
        boot::diagnostic_scripted(
            &disc,
            n,
            watch,
            dump,
            args.iter().any(|a| a == "--native"),
            args.iter().any(|a| a == "--hw"),
            arg_value(&args, "--bp").and_then(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).ok()),
            args.iter().any(|a| a == "--start"),
            arg_value(&args, "--buttons").and_then(|b| u16::from_str_radix(b.trim_start_matches("0x"), 16).ok()).unwrap_or(0),
            &start_after,
            &presses,
            &snaps,
            frame.as_deref(),
        );
        return;
    }
    let seeds = arg_value(&args, "--functions");
    if let Some(out) = arg_value(&args, "--translate") {
        let max: usize = arg_value(&args, "--max").and_then(|m| m.parse().ok()).unwrap_or(300);
        translate(&disc, &out, max, seeds.as_deref());
        return;
    }
    if let Some(n) = arg_value(&args, "--diff-test") {
        let samples: usize = n.parse().unwrap_or(10);
        diff_test(&disc, samples, seeds.as_deref());
        return;
    }

    let screenshot = arg_value(&args, "--screenshot");
    let self_test = arg_value(&args, "--self-test");
    let use_native_window = args.iter().any(|a| a == "--native-window")
        || (gen::is_compiled() && screenshot.is_none() && self_test.is_none());
    run_app(
        &disc,
        screenshot,
        arg_value(&args, "--frame"),
        self_test,
        use_native_window,
    );
    println!("tempo totale: {:?}", started.elapsed());
}
