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

struct Translation {
    program: verify::Program,
    functions: Vec<sh4::discover::Function>,
}

fn discover_translation(
    disc_path: &str,
    max_functions: usize,
    seeds: Option<&str>,
) -> Result<Translation, String> {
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
    Ok(Translation { program, functions })
}

fn translate(disc_path: &str, src_dir: &str, max_functions: usize, seeds: Option<&str>) {
    let Translation { program, functions } = match discover_translation(disc_path, max_functions, seeds) {
        Ok(translation) => translation,
        Err(error) => {
            eprintln!("{error}");
            return;
        }
    };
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

