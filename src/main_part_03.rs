/// Translates `1ST_READ.BIN` into parallel standalone Rust library crates under
/// `{workspace_root}/gen_crates/part_000..part_NNN` so `cargo` compiles every
/// partition concurrently across all CPU cores and caches them across runtime-only updates.
pub(crate) fn translate_crates(
    disc_path: &str,
    workspace_root: &std::path::Path,
    max_functions: usize,
    seeds: Option<&str>,
) -> Result<usize, String> {
    let Translation { program, functions } = discover_translation(disc_path, max_functions, seeds)?;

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

/// Reuses one scratch Canvas for the software overlay path, resizing only when needed.
fn scratch_canvas<'a>(
    slot: &'a mut Option<(i32, i32, canvas::Canvas)>,
    width: i32,
    height: i32,
) -> Option<&'a mut canvas::Canvas> {
    let same_size = matches!(slot, Some((w, h, _)) if *w == width && *h == height);
    if !same_size {
        *slot = canvas::Canvas::new(width, height).map(|c| (width, height, c));
    }
    slot.as_mut().map(|(_, _, c)| c)
}

