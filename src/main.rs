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

mod dc;
mod disc;
mod game;
mod boot;
mod gen;
mod png;
mod sh4;
mod sha256;
mod verify;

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
const DEFAULT_DISC: &str = r"C:\Users\pietr\progetti\segagt\Sega GT.nrg";

/// Trova la copia del gioco: variabile `SEGAGT_DISC`, poi la cartella corrente,
/// poi i percorsi tipici di Windows e Linux.
fn default_disc() -> String {
    if let Ok(p) = std::env::var("SEGAGT_DISC") {
        if !p.is_empty() {
            return p;
        }
    }
    let mut candidates: Vec<String> = vec![
        DEFAULT_DISC.to_string(),
        "Sega GT.nrg".to_string(),
        "sega gt.nrg".to_string(),
        "sega-gt.nrg".to_string(),
    ];
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(var) {
            for name in ["Sega GT.nrg", "segagt/Sega GT.nrg", "Downloads/Sega GT.nrg"] {
                candidates.push(format!("{home}/{name}"));
            }
        }
    }
    for c in &candidates {
        if std::path::Path::new(c).is_file() {
            return c.clone();
        }
    }
    DEFAULT_DISC.to_string()
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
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
        println!("0x{addr:08x}: {word:04x}  {:?} n={} m={} d={}", i.op, i.n, i.m, i.d);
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

/// Gli ingressi delle funzioni da tradurre: l'elenco riconosciuto da Ghidra
/// (offset nel file) se è stato passato, altrimenti la scoperta statica nel
/// codice del gioco, che parte sempre dall'ingresso.
fn function_seeds(tsv: Option<&str>, base: u32, image: &[u8]) -> Vec<u32> {
    const ENTRY: u32 = 0x8C14_0F60;
    if let Some(tsv) = tsv {
        if let Ok(text) = std::fs::read_to_string(tsv) {
            let mut out = Vec::new();
            for line in text.lines() {
                if let Some(off) =
                    line.split('\t').next().and_then(|a| u32::from_str_radix(a, 16).ok())
                {
                    out.push(base.wrapping_add(off));
                }
            }
            if !out.is_empty() {
                return out;
            }
        } else {
            eprintln!("elenco funzioni non letto: {tsv}");
        }
    }
    let mut out = vec![ENTRY];
    out.extend(sh4::discover::scan_seeds(image, base, 6000));
    out
}

/// Traduce il codice SH-4 del disco in moduli Rust, uno per gruppo di
/// funzioni, dentro `src_dir`. Il modulo prodotto è la copia locale del gioco:
/// non va distribuito, si rigenera con `--prepare`.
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
    let functions =
        sh4::discover::discover_from(data, base, &function_seeds(seeds, base, data), max_functions);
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

    const MAX_LINES: usize = 500;
    let mut parts: Vec<Vec<u32>> = Vec::new();
    let mut text = sh4::emit::header();
    let mut lines = text.lines().count();
    let mut current: Vec<u32> = Vec::new();
    let mut write = |idx: usize, text: &str| -> bool {
        match std::fs::write(dir.join(format!("part_{idx:03}.rs")), text) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("scrittura fallita: {e}");
                false
            }
        }
    };

    for f in &functions {
        let code = sh4::emit::emit_function(f);
        let n = code.lines().count();
        if !current.is_empty() && lines + n > MAX_LINES {
            text.push_str(&sh4::emit::lookup(&current));
            if !write(parts.len(), &text) {
                return;
            }
            parts.push(std::mem::take(&mut current));
            text = sh4::emit::header();
            lines = text.lines().count();
        }
        text.push_str(&code);
        lines += n;
        current.push(f.entry);
    }
    if !current.is_empty() {
        text.push_str(&sh4::emit::lookup(&current));
        if !write(parts.len(), &text) {
            return;
        }
        parts.push(current);
    }

    let mut gen = format!(
        "// Generato dal traduttore SH-4 → Rust dalla copia {} ({}).\n\
         // È la copia locale del gioco: non va distribuita.\n\
         use crate::dc::Cpu;\n\n",
        program.revision, program.sha256
    );
    for i in 0..parts.len() {
        gen.push_str(&format!("mod part_{i:03};\n"));
    }
    gen.push_str("\npub fn lookup(addr: u32) -> Option<fn(&mut Cpu)> {\n");
    for i in 0..parts.len() {
        gen.push_str(&format!("    if let Some(f) = part_{i:03}::lookup(addr) {{\n        return Some(f);\n    }}\n"));
    }
    gen.push_str("    None\n}\n");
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
    println!("le tracce di questa copia si producono con --trace e si confrontano con --check-trace");
}

/// Produce la traccia di esecuzione del runtime e la salva.
fn trace_to_file(disc_path: &str, steps: u64, every: u64, out: Option<&str>) {
    match verify::trace(disc_path, steps, every) {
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
        Err(e) => eprintln!("{e}"),
    }
}

/// Confronta la traccia del runtime con quella di riferimento (Flycast, stessa
/// copia). Esce con codice 1 se c'è una divergenza.
fn check_trace(disc_path: &str, path: &str) {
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

    let actual = match verify::trace(disc_path, steps, every) {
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
            steps += 1;
        }
        // il codice tradotto non passa ancora dalle chiamate al BIOS
        if a.cpu.pc != SENTINEL || used_bios {
            skipped += 1;
            continue;
        }
        // B: codice tradotto
        b.cpu.call_target(f.entry, SENTINEL);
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
        }
    }
    println!(
        "funzioni confrontate: {tested}, identiche: {equal}, saltate: {skipped}, non tradotte: {untranslated}"
    );
}

/// L'applicazione vera: avvia il gioco, disegna lo stato a finestra e, se
/// richiesto, salva lo screenshot e il risultato del self-test.
fn run_app(disc_path: &str, shot: Option<String>, self_test: Option<String>) {
    let background = shot.is_some();
    let window = platform::Window::open("Sega GT - ricompilazione statica", WIDTH, HEIGHT, background);
    let canvas = canvas::Canvas::new(WIDTH, HEIGHT);

    let mut g = game::Game::boot(disc_path);
    if let Ok(program) = verify::load(disc_path) {
        verify::check_module(&program);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut frames = 0u32;
    let total_frames: u32 = if shot.is_some() { 120 } else { 600 };

    for frame in 0..total_frames {
        if let Ok(game) = g.as_mut() {
            game.run(400_000);
            lines = game.status_lines();
            if game.stopped.is_some() {
                frames = frame + 1;
                break;
            }
        }
        if let Some(c) = &canvas {
            c.fill(0, 0, WIDTH, HEIGHT, 0x0010_1014);
            c.text(40, 36, "Sega GT (Dreamcast) — ricompilazione statica in Rust", 0x00FF_FFFF);
            c.text(40, 70, "Codice SH-4 del gioco letto dal tuo disco ed eseguito nativamente", 0x0099_A0B0);
            let mut y = 120;
            for line in &lines {
                c.text(40, y, line, 0x00E0_E0E0);
                y += 26;
            }
            y += 20;
            c.text(40, y, "Stato: il gioco si avvia e configura l'hardware della console.", 0x0080_C080);
            c.text(40, y + 26, "Non ha ancora raggiunto una gara: mancano scheda video, disco e comandi.", 0x0080_C080);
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
        frames = frame + 1;
        std::thread::sleep(Duration::from_millis(8));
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
        let detail = match &g {
            Ok(game) => format!(
                "il gioco ricompilato esegue {} istruzioni e raggiunge l'inizializzazione hardware, ma resta nel suo ciclo di avvio: nessun menu, nessuna gara ({})",
                game.cpu.steps,
                game.stopped.clone().unwrap_or_else(|| "ancora in esecuzione".to_string())
            ),
            Err(e) => format!("avvio non riuscito: {e}"),
        };
        let body = format!(
            "{{\"version\":1,\"steps\":[{{\"step\":\"move\",\"passed\":false,\"detail\":\"{detail}\"}},{{\"step\":\"act\",\"passed\":false,\"detail\":\"{detail}\"}},{{\"step\":\"hud\",\"passed\":false,\"detail\":\"{detail}\"}}]}}\n"
        );
        let _ = std::fs::write(path, body);
        println!("self-test salvato in {path}");
    }

    println!("frame disegnati: {frames}");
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
            if matches!(name.as_str(), ".git" | "target" | ".godot" | "shots") {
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
    let args: Vec<String> = std::env::args().collect();
    let disc = arg_value(&args, "--disc").unwrap_or_else(default_disc);
    let started = Instant::now();

    if args.iter().any(|a| a == "--probe-disc") {
        probe_disc(&disc);
        return;
    }
    if args.iter().any(|a| a == "--verify-disc") {
        verify::report(&disc);
        return;
    }
    if args.iter().any(|a| a == "--audit-release") {
        let root = arg_value(&args, "--audit-release")
            .filter(|v| !v.starts_with("--"))
            .unwrap_or_else(|| ".".to_string());
        audit_release(&root);
        return;
    }
    if args.iter().any(|a| a == "--prepare") {
        let max: usize = arg_value(&args, "--max").and_then(|m| m.parse().ok()).unwrap_or(4000);
        prepare(&disc, max, arg_value(&args, "--functions").as_deref());
        return;
    }
    if let Some(path) = arg_value(&args, "--check-trace") {
        check_trace(&disc, &path);
        return;
    }
    if let Some(n) = arg_value(&args, "--trace") {
        let steps: u64 = n.parse().unwrap_or(5_000_000);
        let every: u64 = arg_value(&args, "--every").and_then(|e| e.parse().ok()).unwrap_or(200_000);
        trace_to_file(&disc, steps, every, arg_value(&args, "--trace-out").as_deref());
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
        boot::diagnostic(&disc, n, watch, None, args.iter().any(|a| a == "--native"));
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

    run_app(&disc, arg_value(&args, "--screenshot"), arg_value(&args, "--self-test"));
    println!("tempo totale: {:?}", started.elapsed());
}
