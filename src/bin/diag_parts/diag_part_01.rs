mod gen {
    /// In questo binario non c'e' un modulo tradotto: si esegue l'interprete.
    pub const fn is_compiled() -> bool {
        false
    }

    pub fn lookup(_addr: u32) -> Option<fn(&mut crate::dc::Cpu)> {
        None
    }

    pub fn p1_table() -> &'static [Option<fn(&mut crate::dc::Cpu)>] {
        &[]
    }
}

#[cfg(windows)]
#[path = "../../canvas.rs"]
mod canvas;
#[cfg(not(windows))]
#[path = "../../canvas_sw.rs"]
mod canvas;
#[path = "../../dc/mod.rs"]
mod dc;
#[path = "../../disc.rs"]
mod disc;
#[path = "../../font.rs"]
mod font;
#[path = "../../game.rs"]
mod game;
#[path = "../../gpu/mod.rs"]
mod gpu;
#[path = "../../settings.rs"]
mod settings;
#[path = "../../sh4/mod.rs"]
mod sh4;
#[path = "../../sha256.rs"]
mod sha256;
#[path = "../../verify.rs"]
mod verify;
#[path = "../../audio.rs"]
mod audio;
#[path = "../../boot.rs"]
mod boot;
#[path = "../../png.rs"]
mod png;
#[cfg(windows)]
#[path = "../../win.rs"]
mod win;
#[cfg(not(windows))]
#[path = "../../win_stub.rs"]
mod win;


/// Scarica un pezzo di RAM del guest in formato esadecimale: serve a
/// decodificare a mano il ciclo in cui il gioco e' fermo.
fn dump_ram(g: &mut game::Game, addr: u32, len: u32) {
    println!("RAM da 0x{addr:08x} per {len} byte:");
    let mut a = addr;
    while a < addr.wrapping_add(len) {
        let mut row = format!("  0x{a:08x}:");
        for i in 0..16 {
            let v = g.cpu.mem.read8(a.wrapping_add(i));
            row.push_str(&format!(" {v:02x}"));
        }
        println!("{row}");
        a = a.wrapping_add(16);
    }
}


/// Decodifica un blocco di istruzioni SH-4 con il decoder del runtime:
/// serve a leggere il ciclo in cui il gioco e' fermo.
fn disasm(g: &mut game::Game, addr: u32, len: u32) {
    println!("codice da 0x{addr:08x}:");
    let mut a = addr;
    while a < addr.wrapping_add(len) {
        let raw = u16::from_le_bytes([g.cpu.mem.read8(a), g.cpu.mem.read8(a + 1)]);
        let insn = sh4::decode::decode(raw, a);
        println!("  0x{a:08x}: {raw:04x}  {:?}", insn.op);
        a = a.wrapping_add(2);
    }
}

/// Chi ha scritto l'indirizzo sorvegliato, e con che valore.
fn print_watch(g: &game::Game) {
    if let Some(a) = g.watch {
        println!("scritture su 0x{a:08x} ({}):", g.watch_hits.len());
        for (pc, value, pr) in &g.watch_hits {
            println!(
                "  PC osservato 0x{pc:08x} valore 0x{value:08x} PR osservato 0x{pr:08x} callsite JSR candidato 0x{:08x} (in AOT PC=inizio blocco e PR=fine blocco)",
                pr.wrapping_sub(4)
            );
        }
    }
}

fn print_ta_packet_tail(label: &str, packets: &[[u8; 32]], count: usize) {
    println!("{label} packets={}", packets.len());
    let first = packets.len().saturating_sub(count);
    for (index, packet) in packets.iter().enumerate().skip(first) {
        let words: [u32; 8] = std::array::from_fn(|word| {
            let offset = word * 4;
            u32::from_le_bytes([
                packet[offset],
                packet[offset + 1],
                packet[offset + 2],
                packet[offset + 3],
            ])
        });
        println!(
            "  packet[{index}] pcw=0x{:08x} words={:08x?}",
            words[0], words
        );
    }
}

const EXTRA_FUNCTIONS: &str = include_str!("../../../functions.extra");
const PAL_VECTOR_TEMPLATE: u32 = 0x8C19_3E38;
const PAL_VECTOR_RUNTIME: u32 = 0x8C00_0600;
const PAL_VECTOR_RELOCATED_LITERAL: u32 = 0x8C19_402C;
const PAL_VECTOR_LITERAL_OFFSET: usize = 0x58;
const PAL_VECTOR_BYTES: usize = 0x60;
const PAL_RTE_TEMPLATE: u32 = 0x8C19_3E94;
const PAL_RTE_VECTOR: u32 = 0x8C00_0000;
const PAL_RTE_BYTES: usize = 4;
const PAL_VECTOR_FPU_WRAPPER: u32 = 0x8C1A_7F34;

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

fn build_aot_audit(disc_path: &str, max_functions: usize) -> Result<game::AotAudit, String> {
    let program = verify::load(disc_path)?;
    let data = &program.data;
    let base = 0x8C01_0000u32;
    const BOOTSTRAP: u32 = 0x8C14_0F60;
    let mut p1_seeds = vec![base, BOOTSTRAP];
    p1_seeds.extend(manifest_seeds(EXTRA_FUNCTIONS, &program.sha256, "P1"));
    p1_seeds.push(PAL_VECTOR_RELOCATED_LITERAL);
    p1_seeds.extend(sh4::discover::scan_seeds(data, base, 25000));
    let mut seen = std::collections::BTreeSet::new();
    p1_seeds.retain(|pc| seen.insert(*pc));

    let mut functions = sh4::discover::discover_from(data, base, &p1_seeds, max_functions);
    let p2_seeds = manifest_seeds(EXTRA_FUNCTIONS, &program.sha256, "P2");
    functions.extend(sh4::discover::discover_from(
        data,
        0xAC01_0000,
        &p2_seeds,
        max_functions,
    ));
    let vec_start = (PAL_VECTOR_TEMPLATE - base) as usize;
    if let Some(slice) = data.get(vec_start..vec_start + PAL_VECTOR_BYTES) {
        let mut vector = slice.to_vec();
        vector[PAL_VECTOR_LITERAL_OFFSET..PAL_VECTOR_LITERAL_OFFSET + 4]
            .copy_from_slice(&PAL_VECTOR_RELOCATED_LITERAL.to_le_bytes());
        functions.push(sh4::discover::build_function(
            &vector,
            PAL_VECTOR_RUNTIME,
            PAL_VECTOR_RUNTIME,
            400,
        ));
    }
    let rte_start = (PAL_RTE_TEMPLATE - base) as usize;
    if let Some(slice) = data.get(rte_start..rte_start + PAL_RTE_BYTES) {
        functions.push(sh4::discover::build_function(
            slice,
            PAL_RTE_VECTOR,
            PAL_RTE_VECTOR,
            4,
        ));
    }

    let mut known_blocks = std::collections::HashSet::new();
    let mut context_pcs = std::collections::HashSet::new();
    for f in &functions {
        let is_ctx = f.entry == PAL_VECTOR_RELOCATED_LITERAL || f.entry == PAL_VECTOR_FPU_WRAPPER;
        for b in &f.blocks {
            known_blocks.insert(b.addr);
            if is_ctx {
                let mut pc = b.addr;
                for _ in 0..=b.insns.len() + 1 {
                    context_pcs.insert(pc);
                    pc = pc.wrapping_add(2);
                }
            }
        }
    }
    println!(
        "AOT audit table: {} functions, {} unique block PCs (max_functions={})",
        functions.len(),
        known_blocks.len(),
        max_functions
    );
    Ok(game::AotAudit::new(program.data, known_blocks, context_pcs))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ScriptInput {
    at: u64,
    duration: u64,
    buttons: u16,
    rtrig: u8,
    ltrig: u8,
}

fn parse_press_spec(spec: &str) -> Option<ScriptInput> {
    let mut parts = spec.splitn(3, ':');
    let at: u64 = parts.next()?.parse().ok()?;
    let name = parts.next()?.to_ascii_lowercase();
    let duration: u64 = match parts.next() {
        Some(d) => d.parse().ok()?,
        None => 15_000_000,
    };
    let (buttons, rtrig, ltrig) = match name.as_str() {
        "b" => (0x0002, 0, 0),
        "a" => (0x0004, 0, 0),
        "start" => (0x0008, 0, 0),
        "up" => (0x0010, 0, 0),
        "down" => (0x0020, 0, 0),
        "left" => (0x0040, 0, 0),
        "right" => (0x0080, 0, 0),
        "y" => (0x0200, 0, 0),
        "x" => (0x0400, 0, 0),
        "gas" | "rtrig" => (0, 255, 0),
        "brake" | "ltrig" => (0, 0, 255),
        _ => return None,
    };
    Some(ScriptInput { at, duration, buttons, rtrig, ltrig })
}

fn parse_snap_spec(spec: &str) -> Option<(u64, String)> {
    let (at_s, path) = spec.split_once(':')?;
    let at: u64 = at_s.parse().ok()?;
    if path.is_empty() {
        return None;
    }
    Some((at, path.to_string()))
}

fn stage_name(stage: u32) -> &'static str {
    match stage {
        0 => "ciclo completo",
        1 => "chiamata BIOS",
        2 => "consegna interrupt",
        3 => "esecuzione istruzione",
        4 => "clock video",
        _ => "?",
    }
}

